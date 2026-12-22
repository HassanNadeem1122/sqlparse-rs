//! Statement filters from `filters/others.py`.

use crate::sql::{Kind, NodeId, Statement, Tree};
use crate::tokens::TokenType as T;
use crate::utils::{py_rstrip, split_unquoted_newlines};

/// Python `idx` argument for `token_next_by`, which may be `-1`.
fn next_from(idx: isize) -> Option<usize> {
    (idx >= 0).then_some(idx as usize)
}

// ---------------------------------------------------------------------------
// StripCommentsFilter
// ---------------------------------------------------------------------------

/// Removes comments, keeping SQL hints (`/*+ ... */`, `--+ ...`).
#[derive(Default)]
pub struct StripCommentsFilter;

impl StripCommentsFilter {
    pub(crate) fn process(&mut self, stmt: &mut Statement) {
        let root = stmt.root;
        strip_comments_rec(&mut stmt.tree, root);
    }
}

fn strip_comments_rec(t: &mut Tree, list: NodeId) {
    for sg in t.sublists(list) {
        strip_comments_rec(t, sg);
    }
    strip_comments(t, list);
}

/// `re.search(r'([\r\n]+) *$', value)`: the first run of line breaks that
/// only spaces follow up to the end (or a final newline).
fn trailing_breaks(value: &str) -> Option<&str> {
    let b = value.as_bytes();
    let n = b.len();
    let at_end = |p: usize| p == n || (p + 1 == n && b[p] == b'\n');
    let mut s = 0;
    while s < n {
        if b[s] == b'\r' || b[s] == b'\n' {
            let mut r = s;
            while r < n && (b[r] == b'\r' || b[r] == b'\n') {
                r += 1;
            }
            // Greedy run, then give back one break at a time.
            let mut k = r;
            while k > s {
                let mut p = k;
                while p < n && b[p] == b' ' {
                    p += 1;
                }
                if at_end(p) {
                    return Some(&value[s..k]);
                }
                k -= 1;
            }
        }
        s += 1;
    }
    None
}

fn insert_token_for(t: &mut Tree, comment: NodeId) -> NodeId {
    match trailing_breaks(t.value(comment)).map(str::to_string) {
        Some(br) => t.new_token(T::Newline, br),
        None => t.new_token(T::Whitespace, " "),
    }
}

fn strip_comments(t: &mut Tree, list: NodeId) {
    let is_comment = |t: &Tree, id: NodeId| t.is_instance(id, Kind::Comment) || t.tt_in(id, T::Comment);
    let hints = [T::CommentMultilineHint, T::CommentSingleHint];
    let mut cur = t.next_by(list, None, is_comment);
    while let Some((tidx, token)) = cur {
        let mut tidx = tidx as isize;
        let is_hint = t.tt_any(token, &hints)
            || (t.is_instance(token, Kind::Comment) && t.children(token).first().is_some_and(|&f| t.tt_any(f, &hints)));
        if is_hint {
            cur = t.next_by(list, next_from(tidx), is_comment);
            continue;
        }
        let i = tidx as usize;
        let prev = t.token_prev(list, Some(i), false, false).map(|x| x.1);
        let next = t.token_next(list, Some(i), false, false).map(|x| x.1);
        let paren_open = |t: &Tree, id: NodeId| t.matches(id, T::Punctuation, &["("]);
        let remove = match (prev, next) {
            (None, _) | (_, None) => true,
            (Some(p), Some(n)) => t.is_ws(p) || paren_open(t, p) || t.is_ws(n) || t.matches(n, T::Punctuation, &[")"]),
        };
        if remove {
            if let Some(p) = prev {
                if !paren_open(t, p) {
                    let ins = insert_token_for(t, token);
                    // `tlist.tokens.insert`: no parent is set.
                    t.children_mut(list).insert(i, ins);
                }
            }
            let pos = t.children(list).iter().position(|&c| c == token).expect("comment in list");
            t.children_mut(list).remove(pos);
            tidx -= 1;
        } else {
            let ins = insert_token_for(t, token);
            t.children_mut(list)[i] = ins;
        }
        cur = t.next_by(list, next_from(tidx), is_comment);
    }
}

// ---------------------------------------------------------------------------
// StripWhitespaceFilter
// ---------------------------------------------------------------------------

/// Collapses runs of whitespace to one space and trims the edges.
#[derive(Default)]
pub struct StripWhitespaceFilter;

impl StripWhitespaceFilter {
    pub(crate) fn process(&mut self, stmt: &mut Statement) {
        let root = stmt.root;
        stripws_rec(&mut stmt.tree, root, 0);
    }
}

fn stripws_rec(t: &mut Tree, list: NodeId, depth: usize) {
    for sg in t.sublists(list) {
        stripws_rec(t, sg, depth + 1);
    }
    match t.kind(list) {
        Kind::IdentifierList => stripws_identifierlist(t, list),
        Kind::Parenthesis => stripws_parenthesis(t, list),
        _ => stripws_default(t, list),
    }
    if depth == 0 {
        if let Some(&last) = t.children(list).last() {
            if t.is_ws(last) {
                t.children_mut(list).pop();
            }
        }
    }
}

fn stripws_default(t: &mut Tree, list: NodeId) {
    let mut last_was_ws = false;
    let mut is_first_char = true;
    let kids = t.children(list).to_vec();
    for tok in kids {
        let ws = t.is_ws(tok);
        if ws {
            let v = if last_was_ws || is_first_char { "" } else { " " };
            t.set_value(tok, v.to_string());
        }
        last_was_ws = ws;
        is_first_char = false;
    }
}

fn stripws_identifierlist(t: &mut Tree, list: NodeId) {
    // Remove whitespace right before a comma (issue140).
    let mut last_nl: Option<NodeId> = None;
    for tok in t.children(list).to_vec() {
        if let Some(nl) = last_nl {
            if t.tt_is(tok, T::Punctuation) && t.value(tok) == "," {
                let pos = t.children(list).iter().position(|&c| c == nl).expect("in list");
                t.children_mut(list).remove(pos);
            }
        }
        last_nl = t.is_ws(tok).then_some(tok);
    }
    stripws_default(t, list);
}

fn stripws_parenthesis(t: &mut Tree, list: NodeId) {
    let kids = t.children(list);
    let well_formed = kids.len() >= 2
        && t.matches(kids[0], T::Punctuation, &["("])
        && t.matches(kids[kids.len() - 1], T::Punctuation, &[")"]);
    if !well_formed {
        return stripws_default(t, list);
    }
    while t.is_ws(t.child(list, 1)) {
        t.children_mut(list).remove(1);
    }
    loop {
        let n = t.len(list);
        if n >= 2 && t.is_ws(t.child(list, n - 2)) {
            t.children_mut(list).remove(n - 2);
        } else {
            break;
        }
    }
    let n = t.len(list);
    let inner = t.child(list, n - 2);
    if t.is_group(inner) {
        // Safe to remove the last whitespace of the inner group.
        while t.children(inner).last().is_some_and(|&l| t.is_ws(l)) {
            t.children_mut(inner).pop();
        }
    }
    stripws_default(t, list);
}

// ---------------------------------------------------------------------------
// SpacesAroundOperatorsFilter
// ---------------------------------------------------------------------------

/// Puts one space on each side of operators and comparisons.
#[derive(Default)]
pub struct SpacesAroundOperatorsFilter;

impl SpacesAroundOperatorsFilter {
    pub(crate) fn process(&mut self, stmt: &mut Statement) {
        let root = stmt.root;
        spaces_rec(&mut stmt.tree, root);
    }
}

fn spaces_rec(t: &mut Tree, list: NodeId) {
    for sg in t.sublists(list) {
        spaces_rec(t, sg);
    }
    // ttypes = (T.Operator, T.Comparison): exact matches.
    let is_op = |t: &Tree, id: NodeId| t.tt_any(id, &[T::Operator, T::OperatorComparison]);
    let mut cur = t.next_by(list, None, is_op);
    while let Some((mut tidx, _)) = cur {
        if let Some((_, nxt)) = t.token_next(list, Some(tidx), false, false) {
            if t.ttype(nxt) != Some(T::Whitespace) {
                let ws = t.new_token(T::Whitespace, " ");
                t.insert_after(list, tidx, ws, true);
            }
        }
        if let Some((_, prev)) = t.token_prev(list, Some(tidx), false, false) {
            if t.ttype(prev) != Some(T::Whitespace) {
                let ws = t.new_token(T::Whitespace, " ");
                t.insert_before(list, tidx, ws);
                tidx += 1;
            }
        }
        cur = t.next_by(list, Some(tidx), is_op);
    }
}

// ---------------------------------------------------------------------------
// StripTrailingSemicolonFilter
// ---------------------------------------------------------------------------

/// Drops trailing whitespace and semicolons.
#[derive(Default)]
pub struct StripTrailingSemicolonFilter;

impl StripTrailingSemicolonFilter {
    pub(crate) fn process(&mut self, stmt: &mut Statement) {
        let root = stmt.root;
        let t = &mut stmt.tree;
        while let Some(&last) = t.children(root).last() {
            if t.is_ws(last) || t.value(last) == ";" {
                t.children_mut(root).pop();
            } else {
                break;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// SerializerUnicode
// ---------------------------------------------------------------------------

/// `SerializerUnicode.process`: normalise line breaks to `\n` (outside
/// strings) and strip trailing whitespace from each line.
pub(crate) fn serialize_unicode(text: &str) -> String {
    let lines = split_unquoted_newlines(text);
    let mut out = String::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(py_rstrip(line));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_breaks_regex() {
        assert_eq!(trailing_breaks("-- foo\n"), Some("\n"));
        assert_eq!(trailing_breaks("-- foo\r\n"), Some("\r\n"));
        assert_eq!(trailing_breaks("/* a */"), None);
        assert_eq!(trailing_breaks("-- a\n\n"), Some("\n\n"));
        assert_eq!(trailing_breaks("a\n \n"), Some("\n"));
        assert_eq!(trailing_breaks("a\nb\n"), Some("\n"));
    }
}
