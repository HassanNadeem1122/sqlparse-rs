//! `ReindentFilter` (`filters/reindent.py`): the `reindent=True` layout.

use std::sync::LazyLock;

use crate::sql::{get_cases, Kind, NodeId, Statement, Tree};
use crate::tokens::TokenType as T;
use crate::utils::{has_line_break, py_len, py_splitlines};

static SPLIT_WORDS: LazyLock<regex::RegexSet> = LazyLock::new(|| {
    let words = [
        "FROM",
        "STRAIGHT_JOIN$",
        "JOIN$",
        "AND",
        "OR",
        "GROUP BY",
        "ORDER BY",
        "UNION",
        "VALUES",
        "SET",
        "BETWEEN",
        "EXCEPT",
        "HAVING",
        "LIMIT",
    ];
    regex::RegexSetBuilder::new(words).case_insensitive(true).build().expect("static regex")
});

/// Reindents statements: one clause per line, aligned column lists.
pub struct ReindentFilter {
    n: String,
    width: usize,
    chr: char,
    indent: i64,
    offset: i64,
    wrap_after: i64,
    comma_first: bool,
    indent_columns: bool,
    compact: bool,
    curr_stmt: Option<NodeId>,
    /// `str(self._last_stmt)` ends with a newline; `None` before the first
    /// statement.
    pub(crate) last_stmt_ends_nl: Option<bool>,
    last_func_value: Option<String>,
    /// The lists around the group being processed, outermost first.
    frames: Vec<Frame>,
    indents: Indents,
    /// The longest indent so far. Shorter ones are copied from it.
    pad: String,
}

/// The end of a line that is still being written, as seen by the token that
/// comes next.
#[derive(Clone, Copy, Default)]
struct Line {
    /// Characters since the last line break.
    column: i64,
    /// What Python measures from here. The same as `column`, except right
    /// after a line break, where Python measures the line before it.
    width: i64,
}

/// A walk back from some token that has not reached the start of its line.
#[derive(Clone, Copy, Default)]
struct Scan {
    /// Characters seen so far.
    len: i64,
    /// `Line::column`, once a line break has been seen.
    column: Option<i64>,
}

impl Scan {
    /// Walk back over `nodes`, last one first. Returns the line if it starts
    /// inside them.
    fn back_over(&mut self, t: &Tree, indents: &Indents, nodes: &[NodeId]) -> Option<Line> {
        let mut stack: Vec<NodeId> = Vec::new();
        for &node in nodes.iter().rev() {
            if !t.is_group(node) {
                if let Some(line) = self.back_over_leaf(t, indents, node) {
                    return Some(line);
                }
                continue;
            }
            stack.extend_from_slice(t.children(node));
            while let Some(prev) = stack.pop() {
                if t.is_group(prev) {
                    stack.extend_from_slice(t.children(prev));
                } else if let Some(line) = self.back_over_leaf(t, indents, prev) {
                    return Some(line);
                }
            }
        }
        None
    }

    fn back_over_leaf(&mut self, t: &Tree, indents: &Indents, leaf: NodeId) -> Option<Line> {
        if let Some(indent) = indents.width(t, leaf) {
            let tail = indent + self.len;
            return Some(Line { column: *self.column.get_or_insert(tail), width: tail });
        }
        let value = t.value(leaf);
        // Hot path: this runs for every token on the line, so test for a
        // break without building the list of lines.
        if !has_line_break(value) {
            self.len += py_len(value) as i64;
            return None;
        }
        // The sentinel keeps a trailing break from collapsing.
        let with_dot = format!("{value}.");
        let lines = py_splitlines(&with_dot);
        let tail = py_len(lines[lines.len() - 1]) as i64 - 1 + self.len;
        let column = *self.column.get_or_insert(tail);
        if tail != 0 {
            return Some(Line { column, width: tail });
        }
        if lines.len() > 2 {
            return Some(Line { column, width: py_len(lines[lines.len() - 2]) as i64 });
        }
        self.len = py_len(lines[0]) as i64;
        None
    }

    /// The line, given what comes before the part walked over.
    fn onto(self, before: Line) -> Line {
        Line {
            column: self.column.unwrap_or(self.len + before.column),
            width: if self.len > 0 { self.len + before.column } else { before.width },
        }
    }
}

/// The long indents this filter has written, so that nobody has to count
/// their characters again. They are in the order of their node ids.
#[derive(Default)]
struct Indents(Vec<(NodeId, i64)>);

impl Indents {
    /// Shorter ones are as quick to read as to look up.
    const LONG: usize = 64;

    /// Width of the indent in `leaf`, if `leaf` is a line break and one of
    /// the indents in the list.
    fn width(&self, t: &Tree, leaf: NodeId) -> Option<i64> {
        if t.value(leaf).len() < Self::LONG || !t.is_ws(leaf) {
            return None;
        }
        let i = self.0.binary_search_by_key(&leaf.index(), |(id, _)| id.index()).ok()?;
        Some(self.0[i].1)
    }
}

/// A list whose groups are being processed one after another.
///
/// While that happens only the group at `at` changes, so everything before
/// it stays as it is and a measurement of it stays right.
struct Frame {
    list: NodeId,
    at: usize,
    /// The line before one of the children up to `at`, and which child.
    known: Option<(usize, Line)>,
    /// Scratch space for `line_before_group`.
    scan: Scan,
}

/// Settings for [`ReindentFilter`].
#[derive(Clone, Debug)]
pub struct ReindentOptions {
    /// Number of `chr` characters per indent level. Default 2.
    pub width: usize,
    /// Indent character, a space or a tab. Default space.
    pub chr: char,
    /// Column limit for wrapping comma-separated lists. Default 0: every item on its own line.
    pub wrap_after: usize,
    /// Line break to insert. Default `"\n"`.
    pub n: String,
    /// Start list lines with the comma instead of ending them with it. Default `false`.
    pub comma_first: bool,
    /// Start one indent level in, which indents every line after the first of a statement. Default `false`.
    pub indent_after_first: bool,
    /// Indent columns by `width` instead of the length of the preceding keyword. Default `false`.
    pub indent_columns: bool,
    /// Do not break `CASE` expressions before `WHEN`, `ELSE` and `END`. Default `false`.
    pub compact: bool,
}

impl Default for ReindentOptions {
    fn default() -> Self {
        ReindentOptions {
            width: 2,
            chr: ' ',
            wrap_after: 0,
            n: "\n".into(),
            comma_first: false,
            indent_after_first: false,
            indent_columns: false,
            compact: false,
        }
    }
}

impl ReindentFilter {
    /// Create the filter from its options (Python `ReindentFilter(...)`).
    pub fn new(o: ReindentOptions) -> ReindentFilter {
        ReindentFilter {
            n: o.n,
            width: o.width,
            chr: o.chr,
            indent: if o.indent_after_first { 1 } else { 0 },
            offset: 0,
            wrap_after: o.wrap_after as i64,
            comma_first: o.comma_first,
            indent_columns: o.indent_columns,
            compact: o.compact,
            curr_stmt: None,
            last_stmt_ends_nl: None,
            last_func_value: None,
            frames: Vec::new(),
            indents: Indents::default(),
            pad: String::new(),
        }
    }

    fn leading_ws(&self) -> i64 {
        self.offset + self.indent * self.width as i64
    }

    /// Width of what is already emitted on `token`'s line (Python
    /// `_get_offset`'s measurement, linear since GHSA-cfqr-cjx5-5jcm).
    ///
    /// Walks back from `token` to the group being processed. What comes
    /// before that group is remembered in `frames`, so a long line is
    /// measured once and not again for every group on it.
    fn current_line_len(&mut self, t: &Tree, token: NodeId) -> i64 {
        let mut scan = Scan::default();
        let mut node = token;
        let before = loop {
            if Some(node) == self.curr_stmt {
                break Line::default();
            }
            let Some(parent) = t.parent(node) else { break Line::default() };
            if self.frames.last().is_some_and(|f| f.list == parent && t.child(parent, f.at) == node) {
                break self.line_before_group(t);
            }
            let kids = t.children(parent);
            let Some(pos) = kids.iter().position(|&c| c == node) else { break Line::default() };
            if let Some(line) = scan.back_over(t, &self.indents, &kids[..pos]) {
                return line.width;
            }
            node = parent;
        };
        scan.onto(before).width
    }

    /// The line before the group that is being processed, which is child
    /// `at` of the innermost frame.
    ///
    /// Each frame looks back over its children to the one it measured
    /// last. If the line starts even earlier, the frame outside it has the
    /// rest.
    fn line_before_group(&mut self, t: &Tree) -> Line {
        let top = self.frames.len() - 1;
        let mut i = top;
        let mut line = loop {
            let f = &mut self.frames[i];
            let (from, known) = f.known.unwrap_or((0, Line::default()));
            let mut scan = Scan::default();
            if let Some(line) = scan.back_over(t, &self.indents, &t.children(f.list)[from..f.at]) {
                break line;
            }
            if f.known.is_some() {
                break scan.onto(known);
            }
            let list = f.list;
            f.scan = scan;
            if i == 0 || t.parent(list) != Some(self.frames[i - 1].list) {
                break scan.onto(Line::default());
            }
            i -= 1;
        };
        loop {
            let f = &mut self.frames[i];
            f.known = Some((f.at, line));
            if i == top {
                return line;
            }
            i += 1;
            line = self.frames[i].scan.onto(line);
        }
    }

    /// The plain walk over the whole line, to check the one above against.
    #[cfg(test)]
    fn slow_line_len(&self, t: &Tree, token: NodeId) -> i64 {
        let mut length: i64 = 0;
        let mut node = token;
        while Some(node) != self.curr_stmt {
            let Some(parent) = t.parent(node) else { break };
            let Some(pos) = t.children(parent).iter().position(|&c| c == node) else { break };
            let mut stack: Vec<NodeId> = t.children(parent)[..pos].to_vec();
            while let Some(prev) = stack.pop() {
                if t.is_group(prev) {
                    stack.extend_from_slice(t.children(prev));
                    continue;
                }
                let value = t.value(prev);
                let size = py_len(value) as i64;
                if size == 0 {
                    continue;
                }
                // Hot path: this runs for every token on the line, so test for
                // a break without building the list of lines.
                if !has_line_break(value) {
                    length += size;
                    continue;
                }
                // The sentinel keeps a trailing break from collapsing.
                let with_dot = format!("{value}.");
                let lines = py_splitlines(&with_dot);
                let tail = py_len(lines[lines.len() - 1]) as i64 - 1 + length;
                if tail != 0 {
                    return tail;
                }
                if lines.len() > 2 {
                    return py_len(lines[lines.len() - 2]) as i64;
                }
                length = py_len(lines[0]) as i64;
            }
            node = parent;
        }
        length
    }

    fn get_offset(&mut self, t: &Tree, token: NodeId) -> i64 {
        let w = self.current_line_len(t, token);
        #[cfg(test)]
        assert_eq!(w, self.slow_line_len(t, token));
        w - self.leading_ws().max(0)
    }

    fn nl(&mut self, t: &mut Tree, offset: i64) -> NodeId {
        let n = (self.leading_ws() + offset).max(0) as usize;
        let width = self.chr.len_utf8();
        while self.pad.len() < n * width {
            self.pad.push(self.chr);
        }
        let mut s = String::with_capacity(self.n.len() + n * width);
        s.push_str(&self.n);
        s.push_str(&self.pad[..n * width]);
        // `n` and `chr` can be set to anything. This holds for the usual ones.
        let known = s.len() >= Indents::LONG && self.n == "\n" && matches!(self.chr, ' ' | '\t');
        let id = t.new_token(T::Whitespace, s);
        if known {
            self.indents.0.push((id, n as i64));
        }
        id
    }

    fn next_token(&self, t: &Tree, list: NodeId, idx: Option<usize>) -> Option<(usize, NodeId)> {
        super::next_split_token(t, idx, |from| {
            t.next_by(list, from, |t, id| t.matches_regex_set(id, T::Keyword, &SPLIT_WORDS))
        })
    }

    fn split_kwds(&mut self, t: &mut Tree, list: NodeId) {
        let mut cur = self.next_token(t, list, None);
        while let Some((mut tidx, _)) = cur {
            let prev = t.token_prev(list, Some(tidx), false, false);
            let uprev = match prev {
                Some((_, p)) => t.to_string(p),
                None => "None".to_string(),
            };
            if let Some((pidx, p)) = prev {
                if t.is_ws(p) {
                    t.children_mut(list).remove(pidx);
                    tidx -= 1;
                }
            }
            if !(uprev.ends_with('\n') || uprev.ends_with('\r')) {
                let nl = self.nl(t, 0);
                t.insert_before(list, tidx, nl);
                tidx += 1;
            }
            cur = self.next_token(t, list, Some(tidx));
        }
    }

    fn split_statements(&mut self, t: &mut Tree, list: NodeId) {
        let ttypes = [T::KeywordDML, T::KeywordDDL];
        let mut cur = t.next_by(list, None, |t, id| t.tt_any(id, &ttypes));
        while let Some((mut tidx, _)) = cur {
            let prev = t.token_prev(list, Some(tidx), false, false);
            if let Some((pidx, p)) = prev {
                if t.is_ws(p) {
                    t.children_mut(list).remove(pidx);
                    tidx -= 1;
                }
                let nl = self.nl(t, 0);
                t.insert_before(list, tidx, nl);
                tidx += 1;
            }
            cur = t.next_by(list, Some(tidx), |t, id| t.tt_any(id, &ttypes));
        }
    }

    fn process_node(&mut self, t: &mut Tree, list: NodeId) {
        match t.kind(list) {
            Kind::Where => self.process_where(t, list),
            Kind::Parenthesis => self.process_parenthesis(t, list),
            Kind::Function => self.process_function(t, list),
            Kind::IdentifierList => self.process_identifierlist(t, list),
            Kind::Case => self.process_case(t, list),
            Kind::Values => self.process_values(t, list),
            _ => self.process_default(t, list, true),
        }
    }

    fn process_where(&mut self, t: &mut Tree, list: NodeId) {
        let Some((tidx, _)) = t.next_by(list, None, |t, id| t.matches(id, T::Keyword, &["WHERE"])) else {
            return;
        };
        let nl = self.nl(t, 0);
        t.insert_before(list, tidx, nl);
        self.indent += 1;
        self.process_default(t, list, true);
        self.indent -= 1;
    }

    fn process_parenthesis(&mut self, t: &mut Tree, list: NodeId) {
        let ttypes = [T::KeywordDML, T::KeywordDDL];
        let is_dml_ddl = t.next_by(list, None, |t, id| t.tt_any(id, &ttypes)).is_some();
        let Some((_, first)) = t.next_by(list, None, |t, id| t.matches(id, T::Punctuation, &["("])) else {
            return;
        };
        let add = if is_dml_ddl { 1 } else { 0 };
        self.indent += add;
        if is_dml_ddl {
            let nl = self.nl(t, 0);
            // `tlist.tokens.insert(0, ...)`: parent not set.
            t.children_mut(list).insert(0, nl);
        }
        let off = self.get_offset(t, first) + 1;
        self.offset += off;
        self.process_default(t, list, !is_dml_ddl);
        self.offset -= off;
        self.indent -= add;
    }

    fn process_function(&mut self, t: &mut Tree, list: NodeId) {
        if let Some(&first) = t.children(list).first() {
            self.last_func_value = Some(t.value(first).to_string());
        }
        self.process_default(t, list, true);
    }

    fn process_identifierlist(&mut self, t: &mut Tree, list: NodeId) {
        let mut identifiers: Vec<NodeId> = t
            .children(list)
            .iter()
            .copied()
            .filter(|&c| !(t.is_ws(c) || t.matches(c, T::Punctuation, &[","])))
            .collect();
        if identifiers.is_empty() {
            return self.process_default(t, list, true);
        }
        let num_offset: i64 = if self.indent_columns {
            if self.chr == '\t' {
                1
            } else {
                self.width as i64
            }
        } else {
            let first_ident = identifiers.remove(0);
            let first = t.flatten(first_ident).next().unwrap_or(first_ident);
            if self.chr == '\t' {
                1
            } else {
                self.get_offset(t, first)
            }
        };

        if !t.within(list, Kind::Function) && !t.within(list, Kind::Values) {
            self.offset += num_offset;
            let mut position: i64 = 0;
            for &ident in &identifiers {
                position += py_len(t.value(ident)) as i64 + 1;
                if position > self.wrap_after - self.offset {
                    let mut adjust = 0;
                    let mut token = ident;
                    if self.comma_first {
                        adjust = -2;
                        let idx = t.token_index(list, ident);
                        match t.token_prev(list, Some(idx), true, false) {
                            Some((_, comma)) => token = comma,
                            None => continue,
                        }
                    }
                    let nl = self.nl(t, adjust);
                    let idx = t.token_index(list, token);
                    t.insert_before(list, idx, nl);
                    if self.comma_first {
                        let idx = t.token_index(list, token);
                        if let Some((_, ws)) = t.token_next(list, Some(idx), false, false) {
                            if t.ttype(ws) != Some(T::Whitespace) {
                                let sp = t.new_token(T::Whitespace, " ");
                                t.insert_after(list, idx, sp, true);
                            }
                        }
                    }
                    position = 0;
                }
            }
            self.offset -= num_offset;
        } else {
            // Ensure whitespace after each comma. Python iterates the live
            // list, so inserted tokens are visited too.
            let mut i = 0;
            while i < t.len(list) {
                let token = t.child(list, i);
                let next_ws = t.token_next(list, Some(i), false, false).map(|x| x.1);
                if t.value(token) == "," && next_ws.is_some_and(|n| !t.is_ws(n)) {
                    let sp = t.new_token(T::Whitespace, " ");
                    t.insert_after(list, i, sp, true);
                }
                i += 1;
            }
            let end_at = self.offset + identifiers.iter().map(|&i| py_len(t.value(i)) as i64 + 1).sum::<i64>();
            let mut adjusted_offset = 0;
            if self.wrap_after > 0 && end_at > self.wrap_after - self.offset {
                if let Some(f) = &self.last_func_value {
                    adjusted_offset = -(py_len(f) as i64) - 1;
                }
            }
            self.offset += adjusted_offset;
            self.indent += 1;
            if adjusted_offset < 0 {
                if let Some(&first) = identifiers.first() {
                    let nl = self.nl(t, 0);
                    let idx = t.token_index(list, first);
                    t.insert_before(list, idx, nl);
                }
            }
            let mut position: i64 = 0;
            for &ident in &identifiers {
                position += py_len(t.value(ident)) as i64 + 1;
                if self.wrap_after > 0 && position > self.wrap_after - self.offset {
                    let nl = self.nl(t, 0);
                    let idx = t.token_index(list, ident);
                    t.insert_before(list, idx, nl);
                    position = 0;
                }
            }
            self.indent -= 1;
            self.offset -= adjusted_offset;
        }
        self.process_default(t, list, true);
    }

    fn process_case(&mut self, t: &mut Tree, list: NodeId) {
        let cases = get_cases(t, list, false);
        let mut iter = cases.into_iter();
        let Some((Some(cond0), _)) = iter.next() else {
            return self.process_default(t, list, true);
        };
        let Some(&c0) = cond0.first() else {
            return self.process_default(t, list, true);
        };
        let first = t.flatten(c0).next().unwrap_or(c0);

        let off1 = self.get_offset(t, t.child(list, 0));
        self.offset += off1;
        let off2 = self.get_offset(t, first);
        self.offset += off2;
        for (cond, value) in iter {
            let str_cond: String = cond.iter().flatten().map(|&x| t.to_string(x)).collect();
            let str_value: String = value.iter().map(|&x| t.to_string(x)).collect();
            let end_pos = self.offset + 1 + py_len(&str_cond) as i64 + py_len(&str_value) as i64;
            if !self.compact && end_pos > self.wrap_after {
                let token = match &cond {
                    None => value.first().copied(),
                    Some(c) => c.first().copied(),
                };
                if let Some(token) = token {
                    let nl = self.nl(t, 0);
                    let idx = t.token_index(list, token);
                    t.insert_before(list, idx, nl);
                }
            }
        }
        let when = "WHEN ".len() as i64;
        self.offset += when;
        self.process_default(t, list, true);
        self.offset -= when;
        self.offset -= off2;

        let end = t.next_by(list, None, |t, id| t.matches(id, T::Keyword, &["END"]));
        if let Some((end_idx, _)) = end {
            if !self.compact {
                let nl = self.nl(t, 0);
                t.insert_before(list, end_idx, nl);
            }
        }
        self.offset -= off1;
    }

    fn process_values(&mut self, t: &mut Tree, list: NodeId) {
        let nl = self.nl(t, 0);
        t.insert_before(list, 0, nl);
        let is_paren = |t: &Tree, id: NodeId| t.is_instance(id, Kind::Parenthesis);
        let mut cur = t.next_by(list, None, is_paren);
        let first_token = cur.map(|c| c.1);
        while let Some((tidx, token)) = cur {
            let comma = t.next_by(list, Some(tidx), |t, id| t.matches(id, T::Punctuation, &[","]));
            if let Some((pidx, ptoken)) = comma {
                if self.comma_first {
                    let off = self.get_offset(t, first_token.expect("first exists")) - 2;
                    let nl = self.nl(t, off);
                    t.insert_before(list, pidx, nl);
                } else {
                    let off = self.get_offset(t, token);
                    let nl = self.nl(t, off);
                    let idx = t.token_index(list, ptoken);
                    t.insert_after(list, idx, nl, true);
                }
            }
            cur = t.next_by(list, Some(tidx), is_paren);
        }
    }

    fn process_default(&mut self, t: &mut Tree, list: NodeId, stmts: bool) {
        if stmts {
            self.split_statements(t, list);
        }
        self.split_kwds(t, list);
        self.frames.push(Frame { list, at: 0, known: None, scan: Scan::default() });
        for at in 0..t.len(list) {
            let child = t.child(list, at);
            if t.is_group(child) {
                self.frames.last_mut().expect("pushed above").at = at;
                self.process_node(t, child);
            }
        }
        self.frames.pop();
    }

    pub(crate) fn process(&mut self, stmt: &mut Statement) {
        let root = stmt.root;
        self.curr_stmt = Some(root);
        self.indents.0.clear();
        self.process_node(&mut stmt.tree, root);
        if let Some(ends_nl) = self.last_stmt_ends_nl {
            let nl = if ends_nl { "\n" } else { "\n\n" };
            let tok = stmt.tree.new_token(T::Whitespace, nl);
            stmt.tree.children_mut(root).insert(0, tok);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{format, FormatOptions};

    /// Under test `get_offset` also runs the plain walk and compares.
    #[test]
    fn remembered_lines_match_the_plain_walk() {
        let tuples: Vec<String> = (0..40).map(|i| format!("({i}, 'x{i}')")).collect();
        let tuples = tuples.join(", ");
        let inputs = [
            format!("SELECT f({tuples}), g(1,(2,3),4) FROM t"),
            format!("SELECT * FROM t WHERE (a, b) IN ({tuples}) AND c = 1"),
            format!("INSERT INTO t VALUES {tuples}"),
            format!("SELECT f(a, CASE WHEN x IN ({tuples}) THEN (1, 2) ELSE g((3, 4)) END, (5, 6)) FROM t"),
            "SELECT f((1, 2), -- one\n(3, 4), 'a\nb', (5, 6), /* c\n\n */ (7, (SELECT (8, 9))), (10, 11))".into(),
            "SELECT (((a, (b, c)), \r\n\n (d, e)), \u{2028}(f, g), (é, (日本, 1)))".into(),
        ];
        for sql in &inputs {
            for wrap_after in [0, 30, 1000] {
                for flags in 0..8u32 {
                    let options = FormatOptions {
                        reindent: true,
                        wrap_after,
                        comma_first: flags & 1 != 0,
                        indent_tabs: flags & 2 != 0,
                        indent_width: (flags & 4 != 0).then_some(70),
                        ..Default::default()
                    };
                    assert!(format(sql, &options).is_ok());
                }
            }
        }
    }
}
