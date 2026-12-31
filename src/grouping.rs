//! The grouping engine: turns a flat statement into a tree.
//!
//! A line-by-line port of `sqlparse/engine/grouping.py`. Each `group_*`
//! function keeps Python's loop structure, including two details that are
//! easy to "fix" by accident and would change results:
//!
//! * `_group` and `_group_matching` iterate over a *snapshot* of the child
//!   list and map snapshot positions back with a running offset. Tokens
//!   that were swallowed by a new group are still visited and can become
//!   `prev_`, which affects what the next step groups.
//! * Type tests come in two flavours. A tuple of types in Python
//!   (`t=(T.Name, T.String.Symbol)`) is an exact match; a single type
//!   (`t=T.Name`) matches the whole subtree. Each call site below says
//!   which one it uses.

use crate::error::{Result, SqlParseError};
use crate::sql::{Kind, NodeId, Tree};
use crate::tokens::TokenType as T;

/// Default maximum nesting depth for grouping (DoS guard, same as Python).
pub const MAX_GROUPING_DEPTH: usize = 100;
/// Default maximum children in one list for grouping (DoS guard, same as Python).
pub const MAX_GROUPING_TOKENS: usize = 10000;
/// Hard ceiling on grouping recursion, applied whatever the [`Limits`]
/// say, so that no input can overflow the stack.
///
/// Python gets this protection from its interpreter recursion limit, which
/// `FilterStack.run` turns into `SQLParseError`. Where that limit bites
/// depends on the operation and on the caller's own stack: with
/// `MAX_GROUPING_DEPTH = None`, Python 3.12 parses about 900 nested
/// parentheses but fails to reindent 400. This port accepts 500 for every
/// operation (tested on a 1 MiB stack).
pub const MAX_RECURSION: usize = 500;
/// Ceiling for the passes that walk the tree before any depth limit is
/// applied. Nested `BEGIN ... END` blocks are grouped without recursion, so
/// they can reach these passes at any depth the token limit allows.
///
/// Python fails there with "Maximum recursion depth exceeded" once its
/// interpreter recursion limit is hit; below that, the depth limit rejects
/// the statement in a later pass. Where exactly Python switches depends on
/// how deep the caller's own stack is. Called from the top level of a
/// script, Python 3.12 gives the depth error up to 989 nested blocks and
/// the recursion error from 990, and this constant reproduces that.
pub const MAX_BLOCK_RECURSION: usize = 989;

/// Grouping limits. Python keeps these in module globals
/// (`grouping.MAX_GROUPING_DEPTH`, `grouping.MAX_GROUPING_TOKENS`) that
/// callers may raise or set to `None`; here they live on the [`Lexer`]
/// passed to the `*_with` entry points.
///
/// [`Lexer`]: crate::Lexer
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Maximum nesting depth; `None` disables the check (the recursion
    /// ceiling [`MAX_RECURSION`] still applies).
    pub max_depth: Option<usize>,
    /// Maximum children in one token list; `None` disables the check.
    pub max_tokens: Option<usize>,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_depth: Some(MAX_GROUPING_DEPTH), max_tokens: Some(MAX_GROUPING_TOKENS) }
    }
}

const T_NUMERICAL: [T; 3] = [T::Number, T::NumberInteger, T::NumberFloat];
const T_STRING: [T; 3] = [T::String, T::StringSingle, T::StringSymbol];
const T_NAME: [T; 2] = [T::Name, T::NamePlaceholder];

/// `T_NUMERICAL + T_STRING + T_NAME`, exact-match tuple.
const T_NUM_STR_NAME: [T; 8] =
    [T_NUMERICAL[0], T_NUMERICAL[1], T_NUMERICAL[2], T_STRING[0], T_STRING[1], T_STRING[2], T_NAME[0], T_NAME[1]];

fn check_limits(t: &Tree, list: NodeId, depth: usize) -> Result<()> {
    let limits = t.limits;
    if let Some(max) = limits.max_depth {
        if depth > max {
            return Err(SqlParseError::MaxDepth(max));
        }
    }
    if depth > MAX_RECURSION {
        return Err(SqlParseError::Recursion);
    }
    if let Some(max) = limits.max_tokens {
        if t.len(list) > max {
            return Err(SqlParseError::MaxTokens(max));
        }
    }
    Ok(())
}

fn kind_in(t: &Tree, id: NodeId, kinds: &[Kind]) -> bool {
    kinds.iter().any(|&k| t.is_instance(id, k))
}

// ---------------------------------------------------------------------------
// _group_matching
// ---------------------------------------------------------------------------

/// Open/close markers for the classes grouped by `_group_matching`.
#[derive(Clone, Copy)]
struct Markers {
    kind: Kind,
    open: (T, &'static [&'static str]),
    close: (T, &'static [&'static str]),
}

const PARENTHESIS: Markers =
    Markers { kind: Kind::Parenthesis, open: (T::Punctuation, &["("]), close: (T::Punctuation, &[")"]) };
const SQUARE_BRACKETS: Markers =
    Markers { kind: Kind::SquareBrackets, open: (T::Punctuation, &["["]), close: (T::Punctuation, &["]"]) };
const CASE: Markers = Markers { kind: Kind::Case, open: (T::Keyword, &["CASE"]), close: (T::Keyword, &["END"]) };
const IF: Markers = Markers { kind: Kind::If, open: (T::Keyword, &["IF"]), close: (T::Keyword, &["END IF"]) };
const FOR: Markers =
    Markers { kind: Kind::For, open: (T::Keyword, &["FOR", "FOREACH"]), close: (T::Keyword, &["END LOOP"]) };
const BEGIN: Markers = Markers { kind: Kind::Begin, open: (T::Keyword, &["BEGIN"]), close: (T::Keyword, &["END"]) };

/// Groups built by `_group_matching`; their first and last child are the
/// delimiters.
const DELIMITED_GROUPS: [Kind; 6] =
    [Kind::Parenthesis, Kind::SquareBrackets, Kind::Case, Kind::If, Kind::For, Kind::Begin];

fn group_matching(t: &mut Tree, list: NodeId, m: Markers, depth: usize) -> Result<()> {
    check_limits(t, list, depth)?;
    let mut opens: Vec<usize> = Vec::new();
    let mut tidx_offset = 0usize;
    let snapshot: Vec<NodeId> = t.children(list).to_vec();
    for (idx, &token) in snapshot.iter().enumerate() {
        let tidx = idx - tidx_offset;
        if t.is_ws(token) {
            continue;
        }
        if t.is_group(token) && !t.is_instance(token, m.kind) {
            group_matching(t, token, m, depth + 1)?;
            continue;
        }
        if t.matches(token, m.open.0, m.open.1) {
            opens.push(tidx);
        } else if t.matches(token, m.close.0, m.close.1) {
            let Some(open_idx) = opens.pop() else {
                // Unbalanced close; keep looking for other valid groups.
                continue;
            };
            t.group_tokens(list, m.kind, open_idx, tidx, true, false);
            tidx_offset += tidx - open_idx;
        }
    }
    Ok(())
}

/// Groups `[ ... ]` into a [`Kind::SquareBrackets`] (Python `group_brackets`).
pub fn group_brackets(t: &mut Tree, list: NodeId) -> Result<()> {
    group_matching(t, list, SQUARE_BRACKETS, 0)
}
/// Groups `( ... )` into a [`Kind::Parenthesis`] (Python `group_parenthesis`).
pub fn group_parenthesis(t: &mut Tree, list: NodeId) -> Result<()> {
    group_matching(t, list, PARENTHESIS, 0)
}
/// Groups `CASE ... END` into a [`Kind::Case`] (Python `group_case`).
pub fn group_case(t: &mut Tree, list: NodeId) -> Result<()> {
    group_matching(t, list, CASE, 0)
}
/// Groups `IF ... END IF` into a [`Kind::If`] (Python `group_if`).
pub fn group_if(t: &mut Tree, list: NodeId) -> Result<()> {
    group_matching(t, list, IF, 0)
}
/// Groups `FOR ... END LOOP` and `FOREACH ... END LOOP` into a [`Kind::For`] (Python `group_for`).
pub fn group_for(t: &mut Tree, list: NodeId) -> Result<()> {
    group_matching(t, list, FOR, 0)
}
/// Groups `BEGIN ... END` into a [`Kind::Begin`] (Python `group_begin`).
pub fn group_begin(t: &mut Tree, list: NodeId) -> Result<()> {
    group_matching(t, list, BEGIN, 0)
}

// ---------------------------------------------------------------------------
// _group
// ---------------------------------------------------------------------------

/// `post(tlist, pidx, tidx, nidx) -> (from, to)` callback of `_group`.
type PostFn = dyn Fn(&mut Tree, NodeId, usize, usize, Option<usize>) -> (usize, usize);

/// The callbacks of Python's `_group(tlist, cls, match, valid_prev,
/// valid_next, post, extend, recurse)`.
struct GroupSpec<'a> {
    kind: Kind,
    matcher: &'a dyn Fn(&Tree, NodeId) -> bool,
    valid_prev: &'a dyn Fn(&Tree, NodeId) -> bool,
    valid_next: &'a dyn Fn(&Tree, Option<NodeId>) -> bool,
    /// `post(tlist, pidx, tidx, nidx) -> (from, to)`.
    post: &'a PostFn,
    extend: bool,
    recurse: bool,
}

fn is_delimiter(t: &Tree, list: NodeId, token: Option<NodeId>) -> bool {
    let Some(tok) = token else { return false };
    if !kind_in(t, list, &DELIMITED_GROUPS) {
        return false;
    }
    let kids = t.children(list);
    kids.first() == Some(&tok) || kids.last() == Some(&tok)
}

fn group(t: &mut Tree, list: NodeId, spec: &GroupSpec<'_>, depth: usize) -> Result<()> {
    check_limits(t, list, depth)?;
    let mut tidx_offset: isize = 0;
    let mut pidx: Option<usize> = None;
    let mut prev: Option<NodeId> = None;
    let snapshot: Vec<NodeId> = t.children(list).to_vec();
    for (idx, &token) in snapshot.iter().enumerate() {
        let tidx = idx as isize - tidx_offset;
        if tidx < 0 {
            continue;
        }
        let tidx = tidx as usize;
        if t.is_ws(token) {
            continue;
        }
        if spec.recurse && t.is_group(token) && !t.is_instance(token, spec.kind) {
            group(t, token, spec, depth + 1)?;
        }
        if (spec.matcher)(t, token) {
            let next = t.token_next(list, Some(tidx), true, false);
            let (nidx, next_tok) = (next.map(|x| x.0), next.map(|x| x.1));
            let ok = match prev {
                Some(p) => {
                    (spec.valid_prev)(t, p)
                        && (spec.valid_next)(t, next_tok)
                        && !is_delimiter(t, list, Some(p))
                        && !is_delimiter(t, list, next_tok)
                }
                None => false,
            };
            if ok {
                let p = pidx.expect("prev implies pidx");
                let (from, to) = (spec.post)(t, list, p, tidx, nidx);
                let grp = t.group_tokens(list, spec.kind, from, to, true, spec.extend);
                tidx_offset += to as isize - from as isize;
                pidx = Some(from);
                prev = Some(grp);
                continue;
            }
        }
        pidx = Some(tidx);
        prev = Some(token);
    }
    Ok(())
}

fn post_prev_next(_: &mut Tree, _: NodeId, p: usize, _: usize, n: Option<usize>) -> (usize, usize) {
    (p, n.expect("valid_next guarantees a next token"))
}

fn post_prev_tidx(_: &mut Tree, _: NodeId, p: usize, tidx: usize, _: Option<usize>) -> (usize, usize) {
    (p, tidx)
}

fn post_tidx_next(_: &mut Tree, _: NodeId, _: usize, tidx: usize, n: Option<usize>) -> (usize, usize) {
    (tidx, n.expect("valid_next guarantees a next token"))
}

fn not_none(_: &Tree, _: NodeId) -> bool {
    true
}

fn next_not_none(_: &Tree, n: Option<NodeId>) -> bool {
    n.is_some()
}

fn always(_: &Tree, _: Option<NodeId>) -> bool {
    true
}

/// Groups a typecast such as `x::int` into one [`Kind::Identifier`] (Python `group_typecasts`).
pub fn group_typecasts(t: &mut Tree, list: NodeId) -> Result<()> {
    let spec = GroupSpec {
        kind: Kind::Identifier,
        matcher: &|t, id| t.matches(id, T::Punctuation, &["::"]),
        valid_prev: &not_none,
        valid_next: &next_not_none,
        post: &post_prev_next,
        extend: true,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups `AT TIME ZONE '...'`, the token before it and the `AS` or string after it into one [`Kind::Identifier`]
/// (Python `group_tzcasts`).
pub fn group_tzcasts(t: &mut Tree, list: NodeId) -> Result<()> {
    let spec = GroupSpec {
        kind: Kind::Identifier,
        matcher: &|t, id| t.tt_is(id, T::KeywordTZCast),
        valid_prev: &not_none,
        valid_next: &|t, n| {
            n.is_some_and(|n| t.is_ws(n) || t.matches(n, T::Keyword, &["AS"]) || t.tt_is(n, T::StringSingle))
        },
        post: &post_prev_next,
        extend: true,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups `DATE '2001-09-28'` or `INTERVAL '1' DAY` into a [`Kind::TypedLiteral`] (Python `group_typed_literal`).
pub fn group_typed_literal(t: &mut Tree, list: NodeId) -> Result<()> {
    // M_OPEN = [(T.Name.Builtin, None), (T.Keyword, "TIMESTAMP")]
    let open = |t: &Tree, id: NodeId| t.tt_is(id, T::NameBuiltin) || t.matches(id, T::Keyword, &["TIMESTAMP"]);
    let spec = GroupSpec {
        kind: Kind::TypedLiteral,
        matcher: &open,
        valid_prev: &not_none,
        valid_next: &|t, n| n.is_some_and(|n| t.tt_is(n, T::StringSingle)),
        post: &post_tidx_next,
        extend: false,
        recurse: true,
    };
    group(t, list, &spec, 0)?;
    let spec = GroupSpec {
        kind: Kind::TypedLiteral,
        matcher: &|t, id| t.is_instance(id, Kind::TypedLiteral),
        valid_prev: &not_none,
        valid_next: &|t, n| {
            n.is_some_and(|n| t.matches(n, T::Keyword, &["DAY", "HOUR", "MINUTE", "MONTH", "SECOND", "YEAR"]))
        },
        post: &post_tidx_next,
        extend: true,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups `a.b` and `a->b` into one [`Kind::Identifier`] (Python `group_period`).
pub fn group_period(t: &mut Tree, list: NodeId) -> Result<()> {
    let spec = GroupSpec {
        kind: Kind::Identifier,
        matcher: &|t, id| {
            t.matches(id, T::Punctuation, &["."])
                || t.matches(id, T::Operator, &["->"])
                || t.matches(id, T::Operator, &["->>"])
        },
        // i=(SquareBrackets, Identifier), t=(Name, String.Symbol) exact
        valid_prev: &|t, id| {
            kind_in(t, id, &[Kind::SquareBrackets, Kind::Identifier]) || t.tt_any(id, &[T::Name, T::StringSymbol])
        },
        valid_next: &always,
        post: &|t, list, p, tidx, n| {
            // issue261: validate next_ here and fall back to (pidx, tidx).
            let ok = n.is_some_and(|n| {
                let id = t.child(list, n);
                kind_in(t, id, &[Kind::SquareBrackets, Kind::Function])
                    || t.tt_any(id, &[T::Name, T::StringSymbol, T::Wildcard, T::StringSingle])
            });
            if ok {
                (p, n.unwrap())
            } else {
                (p, tidx)
            }
        },
        extend: true,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups `expr AS alias` into one [`Kind::Identifier`] (Python `group_as`).
pub fn group_as(t: &mut Tree, list: NodeId) -> Result<()> {
    let spec = GroupSpec {
        kind: Kind::Identifier,
        matcher: &|t, id| t.n(id).is_keyword && t.normalized(id) == "AS",
        valid_prev: &|t, id| t.normalized(id) == "NULL" || !t.n(id).is_keyword,
        // not imt(t=(DML, DDL, CTE)) and not None
        valid_next: &|t, n| n.is_some_and(|n| !t.tt_any(n, &[T::KeywordDML, T::KeywordDDL, T::KeywordCTE])),
        post: &post_prev_next,
        extend: true,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups `var := value;`, through the `;` if present, into a [`Kind::Assignment`] (Python `group_assignment`).
pub fn group_assignment(t: &mut Tree, list: NodeId) -> Result<()> {
    let valid = |t: &Tree, id: NodeId| !t.tt_any(id, &[T::Keyword]);
    let spec = GroupSpec {
        kind: Kind::Assignment,
        matcher: &|t, id| t.matches(id, T::Assignment, &[":="]),
        valid_prev: &valid,
        valid_next: &|t, n| n.is_some_and(|n| valid(t, n)),
        post: &|t, list, p, _tidx, n| {
            let n = n.expect("valid_next guarantees a next token");
            let semi = t.next_by(list, Some(n), |t, id| t.matches(id, T::Punctuation, &[";"]));
            // `snidx or nidx`: an index of 0 is impossible here.
            (p, semi.map_or(n, |s| s.0))
        },
        extend: true,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups a comparison such as `a = 1` or `name LIKE 'x%'` into a [`Kind::Comparison`] (Python `group_comparison`).
pub fn group_comparison(t: &mut Tree, list: NodeId) -> Result<()> {
    const SQLCLS: [Kind; 5] =
        [Kind::Parenthesis, Kind::Function, Kind::Identifier, Kind::Operation, Kind::TypedLiteral];
    let valid = |t: &Tree, id: NodeId| {
        t.tt_any(id, &T_NUM_STR_NAME) || kind_in(t, id, &SQLCLS) || (t.n(id).is_keyword && t.normalized(id) == "NULL")
    };
    let spec = GroupSpec {
        kind: Kind::Comparison,
        matcher: &|t, id| t.tt_is(id, T::OperatorComparison),
        valid_prev: &valid,
        valid_next: &|t, n| n.is_some_and(|n| valid(t, n)),
        post: &post_prev_next,
        extend: false,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Python's `@recurse(*cls)` decorator: run `f` on every sublist that is
/// not one of `skip`, children first, then on `list`.
fn recurse(
    t: &mut Tree,
    list: NodeId,
    skip: &[Kind],
    f: &mut dyn FnMut(&mut Tree, NodeId) -> Result<()>,
) -> Result<()> {
    // A loop with its own stack. Nested `BEGIN` blocks can be hundreds of
    // levels deep here, and calls that deep overflow a small thread stack.
    struct Level {
        list: NodeId,
        sublists: std::vec::IntoIter<NodeId>,
    }
    let level = |t: &Tree, list| Level { list, sublists: t.sublists(list).into_iter() };
    let mut open = vec![level(t, list)];
    while let Some(last) = open.last_mut() {
        let list = last.list;
        if let Some(sg) = last.sublists.next() {
            if !kind_in(t, sg, skip) {
                if open.len() > MAX_BLOCK_RECURSION {
                    return Err(SqlParseError::Recursion);
                }
                open.push(level(t, sg));
            }
        } else {
            open.pop();
            f(t, list)?;
        }
    }
    Ok(())
}

/// Wraps each bare or double-quoted name outside an identifier in its own [`Kind::Identifier`]
/// (Python `group_identifier`).
pub fn group_identifier(t: &mut Tree, list: NodeId) -> Result<()> {
    recurse(t, list, &[Kind::Identifier], &mut |t, list| {
        let ttypes = [T::StringSymbol, T::Name];
        let mut cur = t.next_by(list, None, |t, id| t.tt_any(id, &ttypes));
        while let Some((tidx, _)) = cur {
            t.group_tokens(list, Kind::Identifier, tidx, tidx, true, false);
            cur = t.next_by(list, Some(tidx), |t, id| t.tt_any(id, &ttypes));
        }
        Ok(())
    })
}

/// Groups `OVER` with the parenthesis or window name after it into a [`Kind::Over`] (Python `group_over`).
pub fn group_over(t: &mut Tree, list: NodeId) -> Result<()> {
    recurse(t, list, &[Kind::Over], &mut |t, list| {
        let open = |t: &Tree, id: NodeId| t.matches(id, T::Keyword, &["OVER"]);
        let mut cur = t.next_by(list, None, open);
        while let Some((tidx, _)) = cur {
            if let Some((nidx, nxt)) = t.token_next(list, Some(tidx), true, false) {
                // i=Parenthesis, t=T.Name (subtree)
                if t.is_instance(nxt, Kind::Parenthesis) || t.tt_in(nxt, T::Name) {
                    t.group_tokens(list, Kind::Over, tidx, nidx, true, false);
                }
            }
            cur = t.next_by(list, Some(tidx), open);
        }
        Ok(())
    })
}

/// Groups a name and the `[...]` after it, as in `col[1]`, into one [`Kind::Identifier`] (Python `group_arrays`).
pub fn group_arrays(t: &mut Tree, list: NodeId) -> Result<()> {
    let spec = GroupSpec {
        kind: Kind::Identifier,
        matcher: &|t, id| t.is_instance(id, Kind::SquareBrackets),
        valid_prev: &|t, id| {
            kind_in(t, id, &[Kind::SquareBrackets, Kind::Identifier, Kind::Function])
                || t.tt_any(id, &[T::Name, T::StringSymbol])
        },
        valid_next: &always,
        post: &post_prev_tidx,
        extend: true,
        recurse: false,
    };
    group(t, list, &spec, 0)
}

/// Groups an operator and its operands, such as `a + b`, into a [`Kind::Operation`] (Python `group_operator`).
pub fn group_operator(t: &mut Tree, list: NodeId) -> Result<()> {
    const SQLCLS: [Kind; 6] = [
        Kind::SquareBrackets,
        Kind::Parenthesis,
        Kind::Function,
        Kind::Identifier,
        Kind::Operation,
        Kind::TypedLiteral,
    ];
    let valid = |t: &Tree, id: NodeId| {
        t.tt_any(id, &T_NUM_STR_NAME)
            || kind_in(t, id, &SQLCLS)
            || t.matches(id, T::Keyword, &["CURRENT_DATE", "CURRENT_TIME", "CURRENT_TIMESTAMP"])
    };
    let spec = GroupSpec {
        kind: Kind::Operation,
        matcher: &|t, id| t.tt_any(id, &[T::Operator, T::Wildcard]),
        valid_prev: &valid,
        valid_next: &|t, n| n.is_some_and(|n| valid(t, n)),
        post: &|t, list, p, tidx, n| {
            let op = t.child(list, tidx);
            t.set_ttype(op, T::Operator);
            (p, n.expect("valid_next guarantees a next token"))
        },
        extend: false,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups comma-separated items such as `a, b, c` into a [`Kind::IdentifierList`] (Python `group_identifier_list`).
pub fn group_identifier_list(t: &mut Tree, list: NodeId) -> Result<()> {
    const SQLCLS: [Kind; 6] =
        [Kind::Function, Kind::Case, Kind::Identifier, Kind::Comparison, Kind::IdentifierList, Kind::Operation];
    const TTYPES: [T; 11] = [
        T::Number,
        T::NumberInteger,
        T::NumberFloat,
        T::String,
        T::StringSingle,
        T::StringSymbol,
        T::Name,
        T::NamePlaceholder,
        T::Keyword,
        T::Comment,
        T::Wildcard,
    ];
    let valid = |t: &Tree, id: NodeId| {
        kind_in(t, id, &SQLCLS) || t.matches(id, T::Keyword, &["null", "role"]) || t.tt_any(id, &TTYPES)
    };
    let spec = GroupSpec {
        kind: Kind::IdentifierList,
        matcher: &|t, id| t.matches(id, T::Punctuation, &[","]),
        valid_prev: &valid,
        valid_next: &|t, n| n.is_some_and(|n| valid(t, n)),
        post: &post_prev_next,
        extend: true,
        recurse: true,
    };
    group(t, list, &spec, 0)
}

/// Groups a comment plus the comments and line breaks after it into a [`Kind::Comment`], unless they reach the end
/// of the list (Python `group_comments`).
pub fn group_comments(t: &mut Tree, list: NodeId) -> Result<()> {
    recurse(t, list, &[Kind::Comment], &mut |t, list| {
        let is_comment = |t: &Tree, id: NodeId| t.tt_in(id, T::Comment);
        let mut cur = t.next_by(list, None, is_comment);
        while let Some((tidx, _)) = cur {
            let end = t.token_not_matching(list, tidx, |t, id| t.tt_in(id, T::Comment) || t.n(id).is_newline);
            let Some((eidx, _)) = end else {
                // Everything from here on is comment/newline: nothing to
                // group against, and later starts hit the same dead end.
                break;
            };
            let (eidx, _) = t.token_prev(list, Some(eidx), false, false).expect("eidx > tidx");
            t.group_tokens(list, Kind::Comment, tidx, eidx, true, false);
            cur = t.next_by(list, Some(tidx), is_comment);
        }
        Ok(())
    })
}

const WHERE_CLOSE: [&str; 10] =
    ["ORDER BY", "GROUP BY", "LIMIT", "UNION", "UNION ALL", "EXCEPT", "INTERSECT", "HAVING", "RETURNING", "INTO"];

/// Groups `WHERE` up to a keyword such as `GROUP BY` or `LIMIT` into a [`Kind::Where`] (Python `group_where`).
pub fn group_where(t: &mut Tree, list: NodeId) -> Result<()> {
    recurse(t, list, &[Kind::Where], &mut |t, list| {
        let open = |t: &Tree, id: NodeId| t.matches(id, T::Keyword, &["WHERE"]);
        let mut cur = t.next_by(list, None, open);
        while let Some((tidx, _)) = cur {
            let close = t.next_by(list, Some(tidx), |t, id| t.matches(id, T::Keyword, &WHERE_CLOSE));
            let end = match close {
                None => {
                    // `_groupable_tokens[-1]`: brackets exclude their delimiters.
                    let n = t.len(list);
                    if matches!(t.kind(list), Kind::Parenthesis | Kind::SquareBrackets) {
                        t.child(list, n - 2)
                    } else {
                        t.child(list, n - 1)
                    }
                }
                Some((eidx, _)) => t.child(list, eidx - 1),
            };
            let eidx = t.token_index(list, end);
            t.group_tokens(list, Kind::Where, tidx, eidx, true, false);
            cur = t.next_by(list, Some(tidx), open);
        }
        Ok(())
    })
}

/// Groups an expression with the alias after it, as in `count(*) n`, into one [`Kind::Identifier`]
/// (Python `group_aliased`).
pub fn group_aliased(t: &mut Tree, list: NodeId) -> Result<()> {
    const I_ALIAS: [Kind; 6] =
        [Kind::Parenthesis, Kind::Function, Kind::Case, Kind::Identifier, Kind::Operation, Kind::Comparison];
    recurse(t, list, &[], &mut |t, list| {
        let m = |t: &Tree, id: NodeId| kind_in(t, id, &I_ALIAS) || t.tt_in(id, T::Number);
        let mut cur = t.next_by(list, None, m);
        while let Some((tidx, _)) = cur {
            if let Some((nidx, nxt)) = t.token_next(list, Some(tidx), true, false) {
                if t.is_instance(nxt, Kind::Identifier) {
                    t.group_tokens(list, Kind::Identifier, tidx, nidx, true, true);
                }
            }
            cur = t.next_by(list, Some(tidx), m);
        }
        Ok(())
    })
}

/// Groups a name and the parenthesis after it, plus an `OVER` clause if present, into a [`Kind::Function`]: `count(*)`.
/// Skips lists that contain `CREATE` and `TABLE` but no `AS` (Python `group_functions`).
pub fn group_functions(t: &mut Tree, list: NodeId) -> Result<()> {
    recurse(t, list, &[Kind::Function], &mut |t, list| {
        let (mut has_create, mut has_table, mut has_as) = (false, false, false);
        // `value.upper() == 'CREATE'` etc.
        let upper_is = |v: &str, w: &str| {
            if v.is_ascii() {
                v.eq_ignore_ascii_case(w)
            } else {
                crate::sql::py_upper(v) == w
            }
        };
        for &tok in t.children(list) {
            let v = t.value(tok);
            has_create |= upper_is(v, "CREATE");
            has_table |= upper_is(v, "TABLE");
            has_as |= upper_is(v, "AS");
        }
        if has_create && has_table && !has_as {
            return Ok(());
        }
        let name = |t: &Tree, id: NodeId| t.tt_in(id, T::Name);
        let mut cur = t.next_by(list, None, name);
        while let Some((tidx, _)) = cur {
            if let Some((nidx, nxt)) = t.token_next(list, Some(tidx), true, false) {
                if t.is_instance(nxt, Kind::Parenthesis) {
                    let eidx = match t.token_next(list, Some(nidx), true, false) {
                        Some((oidx, over)) if t.is_instance(over, Kind::Over) => oidx,
                        _ => nidx,
                    };
                    t.group_tokens(list, Kind::Function, tidx, eidx, true, false);
                }
            }
            cur = t.next_by(list, Some(tidx), name);
        }
        Ok(())
    })
}

/// Groups an identifier or number with the `ASC` or `DESC` after it into one [`Kind::Identifier`]
/// (Python `group_order`).
pub fn group_order(t: &mut Tree, list: NodeId) -> Result<()> {
    recurse(t, list, &[Kind::Identifier], &mut |t, list| {
        let order = |t: &Tree, id: NodeId| t.tt_in(id, T::KeywordOrder);
        let mut cur = t.next_by(list, None, order);
        while let Some((mut tidx, _)) = cur {
            if let Some((pidx, prev)) = t.token_prev(list, Some(tidx), true, false) {
                if t.is_instance(prev, Kind::Identifier) || t.tt_in(prev, T::Number) {
                    t.group_tokens(list, Kind::Identifier, pidx, tidx, true, false);
                    tidx = pidx;
                }
            }
            cur = t.next_by(list, Some(tidx), order);
        }
        Ok(())
    })
}

/// Moves a [`Kind::Comment`] and the whitespace before it into the group in front (Python `align_comments`).
pub fn align_comments(t: &mut Tree, list: NodeId) -> Result<()> {
    recurse(t, list, &[], &mut |t, list| {
        let is_comment = |t: &Tree, id: NodeId| t.is_instance(id, Kind::Comment);
        let mut cur = t.next_by(list, None, is_comment);
        while let Some((mut tidx, _)) = cur {
            if let Some((pidx, prev)) = t.token_prev(list, Some(tidx), true, false) {
                if t.is_group(prev) {
                    t.group_tokens(list, Kind::TokenList, pidx, tidx, true, true);
                    tidx = pidx;
                }
            }
            cur = t.next_by(list, Some(tidx), is_comment);
        }
        Ok(())
    })
}

/// Groups `VALUES` through the last parenthesis after it into a [`Kind::Values`] (Python `group_values`).
pub fn group_values(t: &mut Tree, list: NodeId) -> Result<()> {
    let mut cur = t.next_by(list, None, |t, id| t.matches(id, T::Keyword, &["VALUES"]));
    let start_idx = cur.map(|c| c.0);
    let mut end_idx: Option<usize> = None;
    while let Some((tidx, tok)) = cur {
        if t.is_instance(tok, Kind::Parenthesis) {
            end_idx = Some(tidx);
        }
        cur = t.token_next(list, Some(tidx), true, false);
    }
    if let (Some(s), Some(e)) = (start_idx, end_idx) {
        t.group_tokens(list, Kind::Values, s, e, true, true);
    }
    Ok(())
}

type GroupFn = fn(&mut Tree, NodeId) -> Result<()>;

/// The grouping passes, in Python's order.
pub const PASSES: [(&str, GroupFn); 25] = [
    ("group_comments", group_comments),
    ("group_brackets", group_brackets),
    ("group_parenthesis", group_parenthesis),
    ("group_case", group_case),
    ("group_if", group_if),
    ("group_for", group_for),
    ("group_begin", group_begin),
    ("group_over", group_over),
    ("group_functions", group_functions),
    ("group_where", group_where),
    ("group_period", group_period),
    ("group_arrays", group_arrays),
    ("group_identifier", group_identifier),
    ("group_order", group_order),
    ("group_typecasts", group_typecasts),
    ("group_tzcasts", group_tzcasts),
    ("group_typed_literal", group_typed_literal),
    ("group_operator", group_operator),
    ("group_comparison", group_comparison),
    ("group_as", group_as),
    ("group_aliased", group_aliased),
    ("group_assignment", group_assignment),
    ("align_comments", align_comments),
    ("group_identifier_list", group_identifier_list),
    ("group_values", group_values),
];

/// Run every grouping pass over the statement rooted at `root`.
pub fn group_statement(t: &mut Tree, root: NodeId) -> Result<()> {
    for (_, f) in PASSES {
        f(t, root)?;
    }
    Ok(())
}
