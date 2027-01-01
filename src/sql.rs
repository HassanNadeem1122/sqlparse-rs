//! The token tree.
//!
//! Python sqlparse represents a parsed statement as a tree of `Token` and
//! `TokenList` objects that point at their parents and get rewritten in
//! place by the grouping engine and the formatting filters. This module
//! stores the same tree in an arena: every node lives in `Tree::nodes` and
//! refers to others by [`NodeId`]. Mutation goes through `&mut Tree`;
//! read-only navigation goes through the cheap [`Node`] handle.
//!
//! Two Python behaviours are kept on purpose because output depends on
//! them:
//!
//! * A group's `value` is computed once, when the group is created (and
//!   appended to when the group is extended). Later edits to its children
//!   do not update it; `to_string()` walks the leaves instead.
//! * `normalized` is fixed at creation time too.

use std::fmt::Write as _;

use crate::lexer::is_space;
use crate::tokens::TokenType;

/// Index of a node inside its [`Tree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub(crate) u32);

impl NodeId {
    #[inline]
    pub(crate) fn ix(self) -> usize {
        self.0 as usize
    }

    /// Position of the node in its tree, below [`Tree::node_count`]. Use it
    /// to keep your own data about nodes in a `Vec`.
    #[inline]
    pub fn index(self) -> usize {
        self.ix()
    }
}

/// The Python class a node corresponds to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A leaf (`sql.Token`).
    Token,
    /// A plain group (`sql.TokenList`). The aligned-indent filter builds one
    /// around a statement; every other group also counts as a `TokenList`
    /// for [`Node::is_instance`].
    TokenList,
    /// One SQL statement, the root of a tree (Python `sql.Statement`).
    Statement,
    /// A name, possibly dotted, aliased or typecast: `a.b AS c`, `x::int` (Python `sql.Identifier`).
    Identifier,
    /// A comma-separated list: `a, b, c` (Python `sql.IdentifierList`).
    IdentifierList,
    /// A typed literal: `DATE '2001-09-28'`, `INTERVAL '2 hours'` (Python `sql.TypedLiteral`).
    TypedLiteral,
    /// `( ... )`, both parentheses included (Python `sql.Parenthesis`).
    Parenthesis,
    /// `[ ... ]`, both brackets included (Python `sql.SquareBrackets`).
    SquareBrackets,
    /// An assignment: `var := val;` (Python `sql.Assignment`).
    Assignment,
    /// An `IF ... END IF` block (Python `sql.If`).
    If,
    /// A `FOR ... END LOOP` or `FOREACH ... END LOOP` block (Python `sql.For`).
    For,
    /// A comparison: `a = 1`, `name LIKE 'x%'` (Python `sql.Comparison`).
    Comparison,
    /// A run of comment and line-break tokens that starts at a comment (Python `sql.Comment`).
    Comment,
    /// A `WHERE` clause, up to the next clause keyword such as `GROUP BY` or `LIMIT` (Python `sql.Where`).
    Where,
    /// An `OVER` clause: `OVER (PARTITION BY a)`, `OVER w` (Python `sql.Over`).
    Over,
    /// A `HAVING` clause (Python `sql.Having`); the grouping engine never creates it.
    Having,
    /// A `CASE ... END` expression (Python `sql.Case`).
    Case,
    /// A function call such as `count(*)`, with its `OVER` clause if present (Python `sql.Function`).
    Function,
    /// A `BEGIN ... END` block (Python `sql.Begin`).
    Begin,
    /// An operator with its operands: `a + b` (Python `sql.Operation`).
    Operation,
    /// A `VALUES` clause with its tuples: `VALUES (1, 2), (3, 4)` (Python `sql.Values`).
    Values,
    /// A group of CLI commands (Python `sql.Command`); the grouping engine never creates it.
    Command,
}

impl Kind {
    /// Class name as Python prints it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Token => "Token",
            Kind::TokenList => "TokenList",
            Kind::Statement => "Statement",
            Kind::Identifier => "Identifier",
            Kind::IdentifierList => "IdentifierList",
            Kind::TypedLiteral => "TypedLiteral",
            Kind::Parenthesis => "Parenthesis",
            Kind::SquareBrackets => "SquareBrackets",
            Kind::Assignment => "Assignment",
            Kind::If => "If",
            Kind::For => "For",
            Kind::Comparison => "Comparison",
            Kind::Comment => "Comment",
            Kind::Where => "Where",
            Kind::Over => "Over",
            Kind::Having => "Having",
            Kind::Case => "Case",
            Kind::Function => "Function",
            Kind::Begin => "Begin",
            Kind::Operation => "Operation",
            Kind::Values => "Values",
            Kind::Command => "Command",
        }
    }

    /// Classes that mix in `NameAliasMixin`.
    pub fn has_name_alias(self) -> bool {
        matches!(self, Kind::Identifier | Kind::Function)
    }
}

/// Storage for one node.
#[derive(Clone, Debug)]
pub(crate) struct NodeData {
    pub kind: Kind,
    pub ttype: Option<TokenType>,
    pub value: String,
    /// Set when `normalized` differs from the current `value`.
    pub normalized: Option<String>,
    pub is_keyword: bool,
    pub is_whitespace: bool,
    pub is_newline: bool,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

/// An arena holding one statement's tree.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub(crate) nodes: Vec<NodeData>,
    /// Limits for the grouping run over this tree.
    pub(crate) limits: crate::grouping::Limits,
}

impl Tree {
    pub(crate) fn with_capacity(n: usize) -> Tree {
        Tree { nodes: Vec::with_capacity(n), limits: Default::default() }
    }

    /// Create a leaf token (Python `sql.Token(ttype, value)`).
    pub fn new_token(&mut self, ttype: TokenType, value: impl Into<String>) -> NodeId {
        let value = value.into();
        let is_keyword = ttype.is_a(TokenType::Keyword);
        let normalized = if is_keyword {
            let up = py_upper(&value);
            (up != value).then_some(up)
        } else {
            None
        };
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(NodeData {
            kind: Kind::Token,
            ttype: Some(ttype),
            value,
            normalized,
            is_keyword,
            is_whitespace: ttype.is_a(TokenType::Whitespace),
            is_newline: ttype.is_a(TokenType::Newline),
            parent: None,
            children: Vec::new(),
        });
        id
    }

    /// Create a group over `children` (Python `grp_cls(tokens)`). Sets the
    /// children's parent and caches the joined value.
    pub fn new_group(&mut self, kind: Kind, children: Vec<NodeId>) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        let mut value = String::new();
        for &c in &children {
            value.push_str(&self.nodes[c.ix()].value);
            self.nodes[c.ix()].parent = Some(id);
        }
        self.nodes.push(NodeData {
            kind,
            ttype: None,
            value,
            normalized: None,
            is_keyword: false,
            is_whitespace: false,
            is_newline: false,
            parent: None,
            children,
        });
        id
    }

    #[inline]
    pub(crate) fn n(&self, id: NodeId) -> &NodeData {
        &self.nodes[id.ix()]
    }

    #[inline]
    pub(crate) fn n_mut(&mut self, id: NodeId) -> &mut NodeData {
        &mut self.nodes[id.ix()]
    }

    /// How many nodes the tree stores, including any that grouping has
    /// taken out of it.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Read handle for a node.
    #[inline]
    pub fn node(&self, id: NodeId) -> Node<'_> {
        Node { tree: self, id }
    }

    /// Children of a node (Python `tlist.tokens`), read-only.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id.ix()].children
    }

    /// Children of a node, mutable (Python `tlist.tokens.insert(...)` and
    /// friends). Like Python, this does not update parent links or cached
    /// group values; use [`Tree::insert_before`] / [`Tree::group_tokens`]
    /// when you want those.
    pub fn children_mut(&mut self, id: NodeId) -> &mut Vec<NodeId> {
        &mut self.nodes[id.ix()].children
    }

    #[inline]
    pub(crate) fn child(&self, id: NodeId, idx: usize) -> NodeId {
        self.nodes[id.ix()].children[idx]
    }

    #[inline]
    pub(crate) fn len(&self, id: NodeId) -> usize {
        self.nodes[id.ix()].children.len()
    }

    #[inline]
    pub(crate) fn is_group(&self, id: NodeId) -> bool {
        self.nodes[id.ix()].kind != Kind::Token
    }

    #[inline]
    pub(crate) fn ttype(&self, id: NodeId) -> Option<TokenType> {
        self.nodes[id.ix()].ttype
    }

    #[inline]
    pub(crate) fn value(&self, id: NodeId) -> &str {
        &self.nodes[id.ix()].value
    }

    /// Replace a node's value, keeping `normalized` at its old content.
    pub fn set_value(&mut self, id: NodeId, value: String) {
        let n = &mut self.nodes[id.ix()];
        if n.normalized.is_none() && n.value != value {
            n.normalized = Some(std::mem::take(&mut n.value));
        }
        n.value = value;
    }

    /// Change a token's type without touching the derived flags, as Python
    /// does when it assigns `token.ttype`.
    pub fn set_ttype(&mut self, id: NodeId, ttype: TokenType) {
        self.nodes[id.ix()].ttype = Some(ttype);
    }

    #[inline]
    pub(crate) fn normalized(&self, id: NodeId) -> &str {
        let n = &self.nodes[id.ix()];
        n.normalized.as_deref().unwrap_or(&n.value)
    }

    #[inline]
    pub(crate) fn kind(&self, id: NodeId) -> Kind {
        self.nodes[id.ix()].kind
    }

    /// Python `isinstance(node, cls)`. Every group is a `TokenList`.
    #[inline]
    pub(crate) fn is_instance(&self, id: NodeId, kind: Kind) -> bool {
        let k = self.kind(id);
        if kind == Kind::TokenList {
            k != Kind::Token
        } else {
            k == kind
        }
    }

    #[inline]
    pub(crate) fn is_ws(&self, id: NodeId) -> bool {
        self.nodes[id.ix()].is_whitespace
    }

    /// Exact type match (`ttype is t`).
    #[inline]
    pub(crate) fn tt_is(&self, id: NodeId, t: TokenType) -> bool {
        self.ttype(id) == Some(t)
    }

    /// Subtree type match (`ttype in t`).
    #[inline]
    pub(crate) fn tt_in(&self, id: NodeId, t: TokenType) -> bool {
        self.ttype(id).is_some_and(|x| x.is_a(t))
    }

    /// Exact match against any type in a tuple (`ttype in (a, b)`).
    #[inline]
    pub(crate) fn tt_any(&self, id: NodeId, ts: &[TokenType]) -> bool {
        self.ttype(id).is_some_and(|x| ts.contains(&x))
    }

    /// `Token.match(ttype, values)` for plain values. Keywords compare
    /// case-insensitively.
    pub(crate) fn matches(&self, id: NodeId, t: TokenType, values: &[&str]) -> bool {
        let n = &self.nodes[id.ix()];
        if n.ttype != Some(t) {
            return false;
        }
        let norm = n.normalized.as_deref().unwrap_or(&n.value);
        if n.is_keyword {
            values.iter().any(|v| ascii_or_py_upper_eq(v, norm))
        } else {
            values.contains(&norm)
        }
    }

    /// `Token.match(ttype, patterns, regex=True)`: any pattern found in
    /// `normalized` (case-insensitive for keywords).
    pub(crate) fn matches_regex(&self, id: NodeId, t: TokenType, patterns: &[&regex::Regex]) -> bool {
        if self.ttype(id) != Some(t) {
            return false;
        }
        let norm = self.normalized(id);
        patterns.iter().any(|p| p.is_match(norm))
    }

    /// `Token.match(ttype, patterns, regex=True)` with all patterns compiled
    /// into one set (same result: any pattern found in `normalized`).
    pub(crate) fn matches_regex_set(&self, id: NodeId, t: TokenType, set: &regex::RegexSet) -> bool {
        self.ttype(id) == Some(t) && set.is_match(self.normalized(id))
    }

    /// All leaves under `id`, in order (`flatten()`).
    pub fn flatten(&self, id: NodeId) -> Flatten<'_> {
        Flatten { tree: self, stack: vec![(id, 0)], root_is_leaf: !self.is_group(id), done: false }
    }

    /// `str(node)`: the concatenated values of all leaves.
    pub fn to_string(&self, id: NodeId) -> String {
        if !self.is_group(id) {
            return self.value(id).to_string();
        }
        let mut s = String::new();
        for leaf in self.flatten(id) {
            s.push_str(self.value(leaf));
        }
        s
    }

    /// `str(node).endswith('\n')`, without building the string.
    pub(crate) fn ends_with_newline(&self, id: NodeId) -> bool {
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            if self.is_group(id) {
                stack.extend_from_slice(self.children(id));
            } else if !self.value(id).is_empty() {
                return self.value(id).ends_with('\n');
            }
        }
        false
    }

    /// Insert `token` at `idx` in `parent`'s children and set its parent.
    pub(crate) fn insert_at(&mut self, parent: NodeId, idx: usize, token: NodeId) {
        self.n_mut(token).parent = Some(parent);
        // Like Python's list.insert, an index past the end appends.
        let idx = idx.min(self.len(parent));
        self.children_mut(parent).insert(idx, token);
    }

    /// Position of `child` among `parent`'s children (identity lookup).
    ///
    /// # Panics
    ///
    /// If `child` is not a direct child of `parent` (Python raises
    /// `ValueError`).
    pub fn token_index(&self, parent: NodeId, child: NodeId) -> usize {
        self.children(parent).iter().position(|&c| c == child).expect("token is not a child of this list")
    }

    // -- TokenList navigation -------------------------------------------

    /// `_token_matching(funcs, start, reverse)`.
    pub(crate) fn token_matching_by(
        &self,
        list: NodeId,
        start: usize,
        reverse: bool,
        mut f: impl FnMut(&Tree, NodeId) -> bool,
    ) -> Option<(usize, NodeId)> {
        let kids = self.children(list);
        if reverse {
            // range(start - 2, -1, -1), starting no further right than the
            // last child (Python raises IndexError past the end).
            let mut i = (start as isize - 2).min(kids.len() as isize - 1);
            while i >= 0 {
                let id = kids[i as usize];
                if f(self, id) {
                    return Some((i as usize, id));
                }
                i -= 1;
            }
            None
        } else {
            (start..kids.len()).map(|i| (i, kids[i])).find(|&(_, id)| f(self, id))
        }
    }

    /// `token_next_by(..., idx=idx)` with an arbitrary predicate. `idx` is
    /// Python's `idx` argument (search starts at `idx + 1`); pass `None`
    /// for the default of `-1`. Combine `i=`, `m=` and `t=` tests inside
    /// the predicate.
    pub fn token_next_by(
        &self,
        list: NodeId,
        idx: Option<usize>,
        f: impl FnMut(&Tree, NodeId) -> bool,
    ) -> Option<(usize, NodeId)> {
        self.next_by(list, idx, f)
    }

    pub(crate) fn next_by(
        &self,
        list: NodeId,
        idx: Option<usize>,
        f: impl FnMut(&Tree, NodeId) -> bool,
    ) -> Option<(usize, NodeId)> {
        let start = idx.map_or(0, |i| i + 1);
        self.token_matching_by(list, start, false, f)
    }

    fn skip_matcher(skip_ws: bool, skip_cm: bool) -> impl Fn(&Tree, NodeId) -> bool {
        move |t: &Tree, id: NodeId| {
            !((skip_ws && t.is_ws(id)) || (skip_cm && (t.tt_in(id, TokenType::Comment) || t.kind(id) == Kind::Comment)))
        }
    }

    /// `token_next(idx, skip_ws, skip_cm)`.
    pub fn token_next(
        &self,
        list: NodeId,
        idx: Option<usize>,
        skip_ws: bool,
        skip_cm: bool,
    ) -> Option<(usize, NodeId)> {
        let idx = idx?;
        self.token_matching_by(list, idx + 1, false, Tree::skip_matcher(skip_ws, skip_cm))
    }

    /// `token_prev(idx, skip_ws, skip_cm)`.
    pub fn token_prev(
        &self,
        list: NodeId,
        idx: Option<usize>,
        skip_ws: bool,
        skip_cm: bool,
    ) -> Option<(usize, NodeId)> {
        let idx = idx?;
        self.token_matching_by(list, idx + 1, true, Tree::skip_matcher(skip_ws, skip_cm))
    }

    /// `token_first(skip_ws, skip_cm)`.
    pub fn token_first(&self, list: NodeId, skip_ws: bool, skip_cm: bool) -> Option<NodeId> {
        self.token_matching_by(list, 0, false, Tree::skip_matcher(skip_ws, skip_cm)).map(|x| x.1)
    }

    /// `token_not_matching(funcs, idx)`: index and id of the first child at
    /// or after `idx` that does *not* satisfy `f`. Unlike
    /// [`Tree::token_next_by`], the search includes `idx` itself.
    pub fn token_not_matching(
        &self,
        list: NodeId,
        idx: usize,
        mut f: impl FnMut(&Tree, NodeId) -> bool,
    ) -> Option<(usize, NodeId)> {
        self.token_matching_by(list, idx, false, |t, id| !f(t, id))
    }

    /// `token_matching(funcs, idx)`: the first child at or after `idx` that
    /// satisfies `f`. Unlike [`Tree::token_next_by`], the search includes
    /// `idx` itself; like Python, only the token is returned.
    pub fn token_matching(&self, list: NodeId, idx: usize, f: impl FnMut(&Tree, NodeId) -> bool) -> Option<NodeId> {
        self.token_matching_by(list, idx, false, f).map(|x| x.1)
    }

    /// `group_tokens(grp_cls, start, end, include_end, extend)`.
    ///
    /// # Panics
    ///
    /// If `start` is not a valid child index of `list`.
    pub fn group_tokens(
        &mut self,
        list: NodeId,
        kind: Kind,
        start: usize,
        end: usize,
        include_end: bool,
        extend: bool,
    ) -> NodeId {
        let first = self.child(list, start);
        let end_idx = (end + include_end as usize).min(self.len(list));
        if extend && self.is_instance(first, kind) {
            let sub: Vec<NodeId> = self.children_mut(list).drain(start + 1..end_idx.max(start + 1)).collect();
            let mut add = String::new();
            for &t in &sub {
                add.push_str(self.value(t));
                self.n_mut(t).parent = Some(first);
            }
            if !add.is_empty() {
                let g = self.n_mut(first);
                if g.normalized.is_none() {
                    g.normalized = Some(g.value.clone());
                }
                g.value.push_str(&add);
            }
            self.children_mut(first).extend(sub);
            first
        } else {
            let end_idx = end_idx.max(start);
            let sub = self.children(list)[start..end_idx].to_vec();
            let grp = self.new_group(kind, sub);
            // Put the group where its tokens were, moving the tail once at
            // most (and not at all when one token becomes one group).
            let children = self.children_mut(list);
            if end_idx == start + 1 {
                children[start] = grp;
            } else {
                children.splice(start..end_idx, std::iter::once(grp));
            }
            self.n_mut(grp).parent = Some(list);
            grp
        }
    }

    /// `insert_before(where, token)` with an index.
    pub fn insert_before(&mut self, list: NodeId, idx: usize, token: NodeId) {
        self.insert_at(list, idx, token);
    }

    /// `insert_after(where, token, skip_ws)` with an index.
    pub fn insert_after(&mut self, list: NodeId, idx: usize, token: NodeId, skip_ws: bool) {
        match self.token_next(list, Some(idx), skip_ws, false) {
            None => {
                self.n_mut(token).parent = Some(list);
                self.children_mut(list).push(token);
            }
            Some((nidx, _)) => self.insert_at(list, nidx, token),
        }
    }

    /// Groups among the children (`get_sublists()`), snapshot.
    pub fn sublists(&self, list: NodeId) -> Vec<NodeId> {
        self.children(list).iter().copied().filter(|&c| self.is_group(c)).collect()
    }

    /// `within(group_cls)`.
    pub fn within(&self, id: NodeId, kind: Kind) -> bool {
        let mut p = self.n(id).parent;
        while let Some(pid) = p {
            if self.is_instance(pid, kind) {
                return true;
            }
            p = self.n(pid).parent;
        }
        false
    }

    /// Parent of `id` (Python `token.parent`). As in Python, tokens inserted
    /// with a raw list insert keep no parent.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.n(id).parent
    }
}

/// Iterator over the leaves of a subtree.
pub struct Flatten<'a> {
    tree: &'a Tree,
    stack: Vec<(NodeId, usize)>,
    root_is_leaf: bool,
    done: bool,
}

impl Iterator for Flatten<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        if self.done {
            return None;
        }
        if self.root_is_leaf {
            self.done = true;
            return self.stack.pop().map(|x| x.0);
        }
        while let Some(top) = self.stack.last_mut() {
            let (id, pos) = *top;
            let kids = self.tree.children(id);
            if pos >= kids.len() {
                self.stack.pop();
                continue;
            }
            top.1 += 1;
            let c = kids[pos];
            if self.tree.is_group(c) {
                self.stack.push((c, 0));
            } else {
                return Some(c);
            }
        }
        self.done = true;
        None
    }
}

/// Python `str.upper()` with a fast ASCII path.
pub(crate) fn py_upper(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_uppercase()
    } else {
        s.to_uppercase()
    }
}

fn ascii_or_py_upper_eq(v: &str, norm: &str) -> bool {
    if v.is_ascii() {
        v.len() == norm.len() && v.bytes().zip(norm.bytes()).all(|(a, b)| a.to_ascii_uppercase() == b)
    } else {
        py_upper(v) == norm
    }
}

/// Python `utils.remove_quotes`.
pub fn remove_quotes(val: &str) -> String {
    let mut cs = val.chars();
    if let (Some(f), Some(l)) = (cs.next(), val.chars().next_back()) {
        if matches!(f, '"' | '\'' | '`') && f == l {
            if val.chars().count() == 1 {
                return String::new();
            }
            return val[f.len_utf8()..val.len() - l.len_utf8()].to_string();
        }
    }
    val.to_string()
}

// ---------------------------------------------------------------------------
// Read-only handle
// ---------------------------------------------------------------------------

/// A borrowed view of one node, with the Python `Token`/`TokenList`
/// query methods.
#[derive(Clone, Copy)]
pub struct Node<'a> {
    pub(crate) tree: &'a Tree,
    pub(crate) id: NodeId,
}

impl PartialEq for Node<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.tree, other.tree) && self.id == other.id
    }
}

impl std::fmt::Debug for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = self.repr_value();
        let q = if value.starts_with('\'') && value.ends_with('\'') { '"' } else { '\'' };
        write!(f, "<{} {q}{value}{q}>", self.repr_name())
    }
}

impl std::fmt::Display for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.is_group() {
            return f.write_str(self.value());
        }
        for leaf in self.tree.flatten(self.id) {
            f.write_str(self.tree.value(leaf))?;
        }
        Ok(())
    }
}

impl<'a> Node<'a> {
    fn wrap(&self, id: NodeId) -> Node<'a> {
        Node { tree: self.tree, id }
    }

    /// Arena id.
    pub fn id(&self) -> NodeId {
        self.id
    }

    /// The tree this node lives in.
    pub fn tree(&self) -> &'a Tree {
        self.tree
    }

    /// Token type; `None` for groups.
    pub fn ttype(&self) -> Option<TokenType> {
        self.tree.ttype(self.id)
    }

    /// Python class of this node.
    pub fn kind(&self) -> Kind {
        self.tree.kind(self.id)
    }

    /// Cached value (see module docs for how it differs from `to_string`).
    pub fn value(&self) -> &'a str {
        self.tree.value(self.id)
    }

    /// Upper-cased value for keywords, the original value otherwise.
    pub fn normalized(&self) -> &'a str {
        self.tree.normalized(self.id)
    }

    /// True for a group, false for a leaf token (Python `is_group`).
    pub fn is_group(&self) -> bool {
        self.tree.is_group(self.id)
    }

    /// True for a leaf created with a `Keyword` type or subtype (Python `is_keyword`).
    pub fn is_keyword(&self) -> bool {
        self.tree.n(self.id).is_keyword
    }

    /// True for a leaf created with a whitespace or newline type (Python `is_whitespace`).
    pub fn is_whitespace(&self) -> bool {
        self.tree.n(self.id).is_whitespace
    }

    /// True for a leaf created with the `Newline` type (Python `is_newline`).
    pub fn is_newline(&self) -> bool {
        self.tree.n(self.id).is_newline
    }

    /// Python `isinstance(self, cls)`.
    pub fn is_instance(&self, kind: Kind) -> bool {
        self.tree.is_instance(self.id, kind)
    }

    /// The group this node is a child of, if any (Python `parent`).
    pub fn parent(&self) -> Option<Node<'a>> {
        self.tree.n(self.id).parent.map(|p| self.wrap(p))
    }

    /// Direct children (empty for leaves).
    pub fn tokens(&self) -> Vec<Node<'a>> {
        self.tree.children(self.id).iter().map(|&c| self.wrap(c)).collect()
    }

    /// Number of direct children.
    pub fn len(&self) -> usize {
        self.tree.len(self.id)
    }

    /// True if the node has no direct children.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Child at `idx`; negative indexes count from the end like Python.
    pub fn get(&self, idx: isize) -> Option<Node<'a>> {
        let kids = self.tree.children(self.id);
        let i = if idx < 0 { kids.len() as isize + idx } else { idx };
        if i < 0 {
            return None;
        }
        kids.get(i as usize).map(|&c| self.wrap(c))
    }

    /// Leaves under this node, in order.
    pub fn flatten(&self) -> impl Iterator<Item = Node<'a>> + 'a {
        let tree = self.tree;
        tree.flatten(self.id).map(move |id| Node { tree, id })
    }

    /// Child groups.
    pub fn sublists(&self) -> Vec<Node<'a>> {
        self.tree.sublists(self.id).into_iter().map(|c| self.wrap(c)).collect()
    }

    /// `Token.match(ttype, values)`; an empty `values` checks the type only.
    pub fn match_(&self, ttype: TokenType, values: &[&str]) -> bool {
        if values.is_empty() {
            return self.tree.tt_is(self.id, ttype);
        }
        self.tree.matches(self.id, ttype, values)
    }

    /// `Token.match(ttype, patterns, regex=True)`: exact type, then any
    /// pattern found in `normalized` (case-insensitive for keywords).
    ///
    /// Like Python, patterns are compiled lazily: a type mismatch returns
    /// `Ok(false)` without compiling anything, and an invalid pattern is an
    /// error only if it is reached before a match.
    ///
    /// # Errors
    ///
    /// [`SqlParseError::InvalidPattern`](crate::SqlParseError) for a pattern
    /// that does not compile (Python raises `re.error`).
    pub fn match_regex(&self, ttype: TokenType, patterns: &[&str]) -> crate::Result<bool> {
        if self.ttype() != Some(ttype) {
            return Ok(false);
        }
        for p in patterns {
            let re = regex::RegexBuilder::new(p)
                .case_insensitive(self.is_keyword())
                .build()
                .map_err(|e| crate::SqlParseError::InvalidPattern(e.to_string()))?;
            if re.is_match(self.normalized()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `within(cls)`: some ancestor is an instance of `kind`.
    pub fn within(&self, kind: Kind) -> bool {
        self.tree.within(self.id, kind)
    }

    /// `is_child_of(other)`.
    pub fn is_child_of(&self, other: Node<'_>) -> bool {
        self.tree.n(self.id).parent == Some(other.id)
    }

    /// `has_ancestor(other)`.
    pub fn has_ancestor(&self, other: Node<'_>) -> bool {
        let mut p = self.tree.n(self.id).parent;
        while let Some(pid) = p {
            if pid == other.id {
                return true;
            }
            p = self.tree.n(pid).parent;
        }
        false
    }

    /// `token_first(skip_ws, skip_cm)`.
    pub fn token_first(&self, skip_ws: bool, skip_cm: bool) -> Option<Node<'a>> {
        self.tree.token_first(self.id, skip_ws, skip_cm).map(|c| self.wrap(c))
    }

    /// `token_next(idx, skip_ws, skip_cm)`.
    pub fn token_next(&self, idx: usize, skip_ws: bool, skip_cm: bool) -> Option<(usize, Node<'a>)> {
        self.tree.token_next(self.id, Some(idx), skip_ws, skip_cm).map(|(i, c)| (i, self.wrap(c)))
    }

    /// `token_prev(idx, skip_ws, skip_cm)`.
    pub fn token_prev(&self, idx: usize, skip_ws: bool, skip_cm: bool) -> Option<(usize, Node<'a>)> {
        self.tree.token_prev(self.id, Some(idx), skip_ws, skip_cm).map(|(i, c)| (i, self.wrap(c)))
    }

    /// `token_next_by(i=kinds)` from the start.
    pub fn token_next_by_kind(&self, kinds: &[Kind]) -> Option<(usize, Node<'a>)> {
        self.tree
            .next_by(self.id, None, |t, id| kinds.iter().any(|&k| t.is_instance(id, k)))
            .map(|(i, c)| (i, self.wrap(c)))
    }

    /// `token_matching(funcs, idx)`: first child at or after `idx` for
    /// which `f` is true.
    pub fn token_matching(&self, idx: usize, mut f: impl FnMut(Node<'a>) -> bool) -> Option<Node<'a>> {
        let tree = self.tree;
        tree.token_matching(self.id, idx, |_, id| f(Node { tree, id })).map(|c| self.wrap(c))
    }

    /// `token_not_matching(funcs, idx)`: index and node of the first child
    /// at or after `idx` for which `f` is false.
    pub fn token_not_matching(&self, idx: usize, mut f: impl FnMut(Node<'a>) -> bool) -> Option<(usize, Node<'a>)> {
        let tree = self.tree;
        tree.token_not_matching(self.id, idx, |_, id| f(Node { tree, id })).map(|(i, c)| (i, self.wrap(c)))
    }

    /// `token_next_by(t=ttype)` (subtree match) from the start.
    pub fn token_next_by_type(&self, ttype: TokenType) -> Option<(usize, Node<'a>)> {
        self.tree.next_by(self.id, None, |t, id| t.tt_in(id, ttype)).map(|(i, c)| (i, self.wrap(c)))
    }

    /// `token_next_by(m=(ttype, values))` from the start. As with
    /// [`Node::match_`], an empty `values` matches on type alone.
    pub fn token_next_by_match(&self, ttype: TokenType, values: &[&str]) -> Option<(usize, Node<'a>)> {
        let tree = self.tree;
        tree.next_by(self.id, None, |_, id| Node { tree, id }.match_(ttype, values)).map(|(i, c)| (i, self.wrap(c)))
    }

    /// Index of `child` in this list.
    ///
    /// # Panics
    ///
    /// If `child` is not a direct child of this node.
    pub fn token_index(&self, child: Node<'_>) -> usize {
        self.tree.token_index(self.id, child.id)
    }

    /// Leaf covering character `offset` (`get_token_at_offset`).
    pub fn get_token_at_offset(&self, offset: usize) -> Option<Node<'a>> {
        let mut idx = 0;
        for leaf in self.flatten() {
            let end = idx + leaf.value().chars().count();
            if idx <= offset && offset < end {
                return Some(leaf);
            }
            idx = end;
        }
        None
    }

    // -- names and aliases ----------------------------------------------

    /// `get_real_name()`.
    pub fn get_real_name(&self) -> Option<String> {
        if !self.kind().has_name_alias() {
            return None;
        }
        let dot_idx =
            self.tree.children(self.id).iter().rposition(|&c| self.tree.matches(c, TokenType::Punctuation, &["."]));
        self.get_first_name(dot_idx, false, false, true)
    }

    /// `get_alias()`.
    pub fn get_alias(&self) -> Option<String> {
        if !self.kind().has_name_alias() {
            return None;
        }
        let t = self.tree;
        if let Some((kw_idx, _)) = t.next_by(self.id, None, |t, id| t.matches(id, TokenType::Keyword, &["AS"])) {
            return self.get_first_name(Some(kw_idx + 1), false, true, false);
        }
        let ws = t.next_by(self.id, None, |t, id| t.tt_in(id, TokenType::Whitespace));
        if self.len() > 2 && ws.is_some() {
            return self.get_first_name(None, true, false, false);
        }
        None
    }

    /// `get_name()`: the alias if non-empty, else the real name.
    pub fn get_name(&self) -> Option<String> {
        match self.get_alias() {
            Some(a) if !a.is_empty() => Some(a),
            _ => self.get_real_name(),
        }
    }

    /// `has_alias()`.
    pub fn has_alias(&self) -> bool {
        self.get_alias().is_some()
    }

    /// `get_parent_name()`.
    pub fn get_parent_name(&self) -> Option<String> {
        let t = self.tree;
        let dot = t.next_by(self.id, None, |t, id| t.matches(id, TokenType::Punctuation, &["."]));
        let prev = t.token_prev(self.id, dot.map(|d| d.0), true, false)?;
        Some(remove_quotes(t.value(prev.1)))
    }

    fn get_first_name(&self, idx: Option<usize>, reverse: bool, keywords: bool, real_name: bool) -> Option<String> {
        let kids = self.tree.children(self.id);
        let slice: &[NodeId] = match idx {
            Some(i) if i > 0 => kids.get(i..).unwrap_or(&[]),
            _ => kids,
        };
        let mut types = vec![TokenType::Name, TokenType::Wildcard, TokenType::StringSymbol];
        if keywords {
            types.push(TokenType::Keyword);
        }
        let visit = |&c: &NodeId| -> Option<Option<String>> {
            let n = self.wrap(c);
            if self.tree.tt_any(c, &types) {
                return Some(Some(remove_quotes(n.value())));
            }
            if matches!(n.kind(), Kind::Identifier | Kind::Function) {
                return Some(if real_name { n.get_real_name() } else { n.get_name() });
            }
            None
        };
        let found = if reverse { slice.iter().rev().find_map(visit) } else { slice.iter().find_map(visit) };
        found.flatten()
    }

    // -- class-specific helpers -----------------------------------------

    /// `Statement.get_type()`.
    pub fn get_type(&self) -> String {
        let t = self.tree;
        let Some(first) = t.token_first(self.id, true, true) else {
            return "UNKNOWN".into();
        };
        if t.tt_any(first, &[TokenType::KeywordDML, TokenType::KeywordDDL]) {
            return t.normalized(first).to_string();
        }
        if t.tt_is(first, TokenType::KeywordCTE) {
            let mut tidx = Some(t.token_index(self.id, first));
            while tidx.is_some() {
                let nxt = t.token_next(self.id, tidx, true, false);
                tidx = nxt.map(|x| x.0);
                if let Some((_, tok)) = nxt {
                    if matches!(t.kind(tok), Kind::Identifier | Kind::IdentifierList) {
                        let n2 = t.token_next(self.id, tidx, true, false);
                        tidx = n2.map(|x| x.0);
                        if let Some((_, tok2)) = n2 {
                            if t.tt_is(tok2, TokenType::KeywordDML) {
                                return t.normalized(tok2).to_string();
                            }
                        }
                    }
                }
            }
        }
        "UNKNOWN".into()
    }

    /// `Identifier.is_wildcard()`.
    pub fn is_wildcard(&self) -> bool {
        self.token_next_by_type(TokenType::Wildcard).is_some()
    }

    /// `Identifier.get_typecast()`.
    pub fn get_typecast(&self) -> Option<String> {
        let t = self.tree;
        let m = t.next_by(self.id, None, |t, id| t.matches(id, TokenType::Punctuation, &["::"]));
        let (_, nxt) = t.token_next(self.id, m.map(|x| x.0), false, false)?;
        Some(t.value(nxt).to_string())
    }

    /// `Identifier.get_ordering()`.
    pub fn get_ordering(&self) -> Option<String> {
        self.token_next_by_type(TokenType::KeywordOrder).map(|(_, n)| n.normalized().to_string())
    }

    /// `Identifier.get_array_indices()`: the inside of each `[...]`.
    pub fn get_array_indices(&self) -> Vec<Vec<Node<'a>>> {
        self.tokens()
            .into_iter()
            .filter(|n| n.kind() == Kind::SquareBrackets)
            .map(|sq| {
                let k = sq.tokens();
                if k.len() >= 2 {
                    k[1..k.len() - 1].to_vec()
                } else {
                    Vec::new()
                }
            })
            .collect()
    }

    /// `IdentifierList.get_identifiers()`.
    pub fn get_identifiers(&self) -> Vec<Node<'a>> {
        self.tokens().into_iter().filter(|n| !(n.is_whitespace() || n.match_(TokenType::Punctuation, &[","]))).collect()
    }

    /// `Comment.is_multiline()`.
    pub fn is_multiline(&self) -> bool {
        self.get(0).is_some_and(|f| f.ttype() == Some(TokenType::CommentMultiline))
    }

    /// `Comparison.left`.
    pub fn left(&self) -> Option<Node<'a>> {
        self.get(0)
    }

    /// `Comparison.right`.
    pub fn right(&self) -> Option<Node<'a>> {
        self.get(-1)
    }

    /// `Case.get_cases(skip_ws)`: `(condition, value)` pairs; the condition
    /// is `None` for ELSE.
    pub fn get_cases(&self, skip_ws: bool) -> Vec<(Option<Vec<Node<'a>>>, Vec<Node<'a>>)> {
        get_cases(self.tree, self.id, skip_ws)
            .into_iter()
            .map(|(c, v)| {
                (
                    c.map(|c| c.into_iter().map(|id| self.wrap(id)).collect()),
                    v.into_iter().map(|id| self.wrap(id)).collect(),
                )
            })
            .collect()
    }

    /// `Function.get_parameters()`.
    pub fn get_parameters(&self) -> Vec<Node<'a>> {
        let Some((_, paren)) = self.token_next_by_kind(&[Kind::Parenthesis]) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for tok in paren.tokens() {
            if tok.kind() == Kind::IdentifierList {
                return tok.get_identifiers();
            }
            if matches!(tok.kind(), Kind::Function | Kind::Identifier | Kind::TypedLiteral)
                || tok.ttype().is_some_and(|t| t.is_a(TokenType::Literal))
            {
                result.push(tok);
            }
        }
        result
    }

    /// `Function.get_window()`: last token of the OVER clause.
    pub fn get_window(&self) -> Option<Node<'a>> {
        let (_, over) = self.token_next_by_kind(&[Kind::Over])?;
        over.get(-1)
    }

    // -- debugging --------------------------------------------------------

    fn repr_name(&self) -> &'static str {
        match self.ttype() {
            Some(t) if !self.is_group() => t.short_name(),
            _ => self.kind().name(),
        }
    }

    fn repr_value(&self) -> String {
        let raw = self.to_string();
        let raw: String =
            if raw.chars().count() > 7 { raw.chars().take(6).chain("...".chars()).collect() } else { raw };
        collapse_ws(&raw)
    }

    /// `_pprint_tree()` output as a string.
    pub fn pprint_tree(&self, max_depth: Option<usize>) -> String {
        let mut out = String::new();
        self.pprint_into(&mut out, max_depth, 0, "");
        out
    }

    fn pprint_into(&self, out: &mut String, max_depth: Option<usize>, depth: usize, pre_: &str) {
        let toks = self.tokens();
        let count = toks.len();
        for (idx, tok) in toks.iter().enumerate() {
            let cls = tok.repr_name();
            let value = tok.repr_value();
            let last = idx + 1 == count;
            let pre = if last { "`- " } else { "|- " };
            let q = if value.starts_with('\'') && value.ends_with('\'') { '"' } else { '\'' };
            let _ = writeln!(out, "{pre_}{pre}{idx} {cls} {q}{value}{q}");
            if tok.is_group() && max_depth.is_none_or(|m| depth < m) {
                let parent_pre = if last { "   " } else { "|  " };
                tok.pprint_into(out, max_depth, depth + 1, &format!("{pre_}{parent_pre}"));
            }
        }
    }
}

/// `re.sub(r'\s+', ' ', s)`.
fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for c in s.chars() {
        if is_space(c) {
            if !in_ws {
                out.push(' ');
            }
            in_ws = true;
        } else {
            out.push(c);
            in_ws = false;
        }
    }
    out
}

/// Shared implementation of `Case.get_cases`.
pub(crate) fn get_cases(t: &Tree, case: NodeId, skip_ws: bool) -> Vec<(Option<Vec<NodeId>>, Vec<NodeId>)> {
    #[derive(PartialEq, Clone, Copy)]
    enum Mode {
        Condition,
        Value,
        Off,
    }
    let mut ret: Vec<(Option<Vec<NodeId>>, Vec<NodeId>)> = Vec::new();
    let mut mode = Mode::Condition;
    for &tok in t.children(case) {
        if t.matches(tok, TokenType::Keyword, &["CASE"]) || (skip_ws && t.tt_in(tok, TokenType::Whitespace)) {
            continue;
        } else if t.matches(tok, TokenType::Keyword, &["WHEN"]) {
            ret.push((Some(Vec::new()), Vec::new()));
            mode = Mode::Condition;
        } else if t.matches(tok, TokenType::Keyword, &["THEN"]) {
            mode = Mode::Value;
        } else if t.matches(tok, TokenType::Keyword, &["ELSE"]) {
            ret.push((None, Vec::new()));
            mode = Mode::Value;
        } else if t.matches(tok, TokenType::Keyword, &["END"]) {
            mode = Mode::Off;
        }
        if mode != Mode::Off && ret.is_empty() {
            ret.push((Some(Vec::new()), Vec::new()));
        }
        match mode {
            Mode::Condition => {
                // The last entry always has a condition list here: only
                // WHEN and the first token select this mode, and both push one.
                if let Some(c) = ret.last_mut().and_then(|r| r.0.as_mut()) {
                    c.push(tok);
                }
            }
            Mode::Value => ret.last_mut().expect("non-empty").1.push(tok),
            Mode::Off => {}
        }
    }
    ret
}

// ---------------------------------------------------------------------------
// Statement
// ---------------------------------------------------------------------------

/// One parsed SQL statement: an arena plus the id of its root node.
#[derive(Clone, Debug)]
pub struct Statement {
    pub(crate) tree: Tree,
    pub(crate) root: NodeId,
}

impl Statement {
    pub(crate) fn from_tokens<'t>(tokens: impl IntoIterator<Item = (TokenType, &'t str)>, hint: usize) -> Statement {
        let mut tree = Tree::with_capacity(hint + hint / 2 + 1);
        let ids: Vec<NodeId> = tokens.into_iter().map(|(tt, v)| tree.new_token(tt, v)).collect();
        let root = tree.new_group(Kind::Statement, ids);
        Statement { tree, root }
    }

    /// Root node.
    pub fn root(&self) -> Node<'_> {
        self.tree.node(self.root)
    }

    /// Root id.
    pub fn root_id(&self) -> NodeId {
        self.root
    }

    /// The arena.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// Mutable arena, for custom filters.
    pub fn tree_mut(&mut self) -> &mut Tree {
        &mut self.tree
    }

    /// Statement type (`SELECT`, `INSERT`, ... or `UNKNOWN`).
    pub fn get_type(&self) -> String {
        self.root().get_type()
    }

    /// Top-level tokens.
    pub fn tokens(&self) -> Vec<Node<'_>> {
        self.root().tokens()
    }

    /// Leaves in order.
    pub fn flatten(&self) -> impl Iterator<Item = Node<'_>> + '_ {
        self.root().flatten()
    }

    /// Tree dump in Python's `_pprint_tree()` format.
    pub fn pprint_tree(&self) -> String {
        self.root().pprint_tree(None)
    }
}

impl std::fmt::Display for Statement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.root().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_quotes_cases() {
        assert_eq!(remove_quotes("'foo'"), "foo");
        assert_eq!(remove_quotes("\"foo\""), "foo");
        assert_eq!(remove_quotes("`foo`"), "foo");
        assert_eq!(remove_quotes("foo"), "foo");
        assert_eq!(remove_quotes("\""), "");
        assert_eq!(remove_quotes(""), "");
    }

    #[test]
    fn group_value_is_cached() {
        let mut t = Tree::default();
        let a = t.new_token(TokenType::Name, "a");
        let b = t.new_token(TokenType::Whitespace, " ");
        let g = t.new_group(Kind::Identifier, vec![a, b]);
        t.set_value(b, String::new());
        assert_eq!(t.value(g), "a ");
        assert_eq!(t.to_string(g), "a");
    }
}
