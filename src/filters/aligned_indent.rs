//! `AlignedIndentFilter` (`filters/aligned_indent.py`): the
//! `reindent_aligned=True` layout, which right-aligns clause keywords.

use std::sync::LazyLock;

use regex::Regex;

use crate::sql::{get_cases, Kind, NodeId, Statement, Tree};
use crate::tokens::TokenType as T;
use crate::utils::{py_len, py_split_ws};

const JOIN_WORDS: &str = r"((LEFT\s+|RIGHT\s+|FULL\s+)?(INNER\s+|OUTER\s+|STRAIGHT\s+)?|(CROSS\s+|NATURAL\s+)?)?JOIN\b";
const BY_WORDS: &str = r"(GROUP|ORDER)\s+BY\b";

fn ci(p: &str) -> Regex {
    regex::RegexBuilder::new(p).case_insensitive(true).build().expect("static regex")
}

static JOIN_RE: LazyLock<Regex> = LazyLock::new(|| ci(JOIN_WORDS));
static BY_RE: LazyLock<Regex> = LazyLock::new(|| ci(BY_WORDS));
static SPLIT_WORDS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        "FROM", JOIN_WORDS, "ON", BY_WORDS, "WHERE", "AND", "OR", "HAVING", "LIMIT", "UNION", "VALUES", "SET", "BETWEEN",
        "EXCEPT",
    ]
    .iter()
    .map(|p| ci(p))
    .collect()
});

/// Aligned reindentation: `SELECT`, `FROM`, `WHERE`, ... right-aligned in
/// a column.
pub struct AlignedIndentFilter {
    n: String,
    offset: i64,
    indent: i64,
    chr: char,
    max_kwd_len: i64,
}

impl AlignedIndentFilter {
    pub fn new(chr: char) -> AlignedIndentFilter {
        AlignedIndentFilter { n: "\n".into(), offset: 0, indent: 0, chr, max_kwd_len: "select".len() as i64 }
    }

    fn nl(&self, t: &mut Tree, offset: i64) -> NodeId {
        let indent = self.indent * (2 + self.max_kwd_len);
        let n = (self.max_kwd_len + offset + indent + self.offset).max(0) as usize;
        let mut s = self.n.clone();
        s.extend(std::iter::repeat_n(self.chr, n));
        t.new_token(T::Whitespace, s)
    }

    /// `nl(offset=str)`: offset is `-len(str)`.
    fn nl_str(&self, t: &mut Tree, s: &str) -> NodeId {
        self.nl(t, -(py_len(s) as i64))
    }

    fn process_statement(&mut self, t: &mut Tree, list: NodeId) {
        if let Some(&first) = t.kids(list).first() {
            if t.is_ws(first) && self.indent == 0 {
                t.kids_mut(list).remove(0);
            }
        }
        // `self._process(sql.TokenList(tlist.tokens))`: a new TokenList
        // that *shares* the statement's list and reparents the tokens.
        let kids = std::mem::take(t.kids_mut(list));
        let tmp = t.new_group(Kind::TokenList, kids);
        self.process_node(t, tmp);
        let kids = std::mem::take(t.kids_mut(tmp));
        *t.kids_mut(list) = kids;
    }

    fn process_parenthesis(&mut self, t: &mut Tree, list: NodeId) {
        let has_select = t.next_by(list, None, |t, id| t.matches(id, T::KeywordDML, &["SELECT"])).is_some();
        if has_select {
            self.indent += 1;
            let nl = self.nl_str(t, "SELECT");
            t.insert_after(list, 0, nl, true);
            self.process_default(t, list);
            self.indent -= 1;
            let nl = self.nl(t, 1);
            let last = t.len(list) - 1;
            t.insert_before(list, last, nl);
        }
    }

    fn process_identifierlist(&mut self, t: &mut Tree, list: NodeId) {
        let mut identifiers: Vec<NodeId> = t
            .kids(list)
            .iter()
            .copied()
            .filter(|&c| !(t.is_ws(c) || t.matches(c, T::Punctuation, &[","])))
            .collect();
        if !identifiers.is_empty() {
            identifiers.remove(0);
        }
        for ident in identifiers {
            let nl = self.nl(t, 1);
            let idx = t.token_index(list, ident);
            t.insert_before(list, idx, nl);
        }
        self.process_default(t, list);
    }

    fn process_case(&mut self, t: &mut Tree, list: NodeId) {
        let offset_ = ("case ".len() + "when ".len()) as i64;
        let mut cases = get_cases(t, list, true);
        if let Some((_, end)) = t.next_by(list, None, |t, id| t.matches(id, T::Keyword, &["END"])) {
            cases.push((None, vec![end]));
        }
        let widths: Vec<usize> = cases
            .iter()
            .map(|(cond, _)| match cond {
                Some(c) if !c.is_empty() => {
                    let parts: Vec<String> = c.iter().map(|&x| t.to_string(x)).collect();
                    py_len(&parts.join(" "))
                }
                _ => 0,
            })
            .collect();
        let max_w = widths.iter().copied().max().unwrap_or(0);
        for (i, (cond, value)) in cases.iter().enumerate() {
            let stmt = match cond {
                Some(c) if !c.is_empty() => Some(c[0]),
                _ => value.first().copied(),
            };
            let Some(stmt) = stmt else { continue };
            if i > 0 {
                let off = offset_ - py_len(&t.to_string(stmt)) as i64;
                let nl = self.nl(t, off);
                let idx = t.token_index(list, stmt);
                t.insert_before(list, idx, nl);
            }
            if let Some(c) = cond {
                if let Some(&last) = c.last() {
                    let ws: String = std::iter::repeat_n(self.chr, max_w - widths[i]).collect();
                    let tok = t.new_token(T::Whitespace, ws);
                    let idx = t.token_index(list, last);
                    t.insert_after(list, idx, tok, true);
                }
            }
        }
    }

    fn next_token(&self, t: &Tree, list: NodeId, idx: Option<usize>) -> Option<(usize, NodeId)> {
        let pats: Vec<&Regex> = SPLIT_WORDS.iter().collect();
        let found = t.next_by(list, idx, |t, id| t.matches_regex(id, T::Keyword, &pats));
        if let Some((tidx, tok)) = found {
            if t.normalized(tok) == "BETWEEN" {
                let found = self.next_token(t, list, Some(tidx));
                if let Some((tidx2, tok2)) = found {
                    if t.normalized(tok2) == "AND" {
                        return self.next_token(t, list, Some(tidx2));
                    }
                }
                return found;
            }
        }
        found
    }

    fn split_kwds(&mut self, t: &mut Tree, list: NodeId) {
        let mut cur = self.next_token(t, list, None);
        while let Some((mut tidx, token)) = cur {
            let indent_str = if t.matches_regex(token, T::Keyword, &[&JOIN_RE]) || t.matches_regex(token, T::Keyword, &[&BY_RE]) {
                py_split_ws(t.value(token)).next().unwrap_or("").to_string()
            } else {
                t.to_string(token)
            };
            let nl = self.nl_str(t, &indent_str);
            let idx = t.token_index(list, token);
            t.insert_before(list, idx, nl);
            tidx += 1;
            cur = self.next_token(t, list, Some(tidx));
        }
    }

    fn process_default(&mut self, t: &mut Tree, list: NodeId) {
        self.split_kwds(t, list);
        for sg in t.sublists(list) {
            let idx = t.token_index(list, sg);
            let prev = t.token_prev(list, Some(idx), true, false);
            let off = match prev {
                Some((_, p)) if t.matches_regex(p, T::Keyword, &[&BY_RE]) => 3,
                _ => 0,
            };
            self.offset += off;
            self.process_node(t, sg);
            self.offset -= off;
        }
    }

    fn process_node(&mut self, t: &mut Tree, list: NodeId) {
        match t.kind(list) {
            Kind::Statement => self.process_statement(t, list),
            Kind::Parenthesis => self.process_parenthesis(t, list),
            Kind::IdentifierList => self.process_identifierlist(t, list),
            Kind::Case => self.process_case(t, list),
            _ => self.process_default(t, list),
        }
    }

    pub(crate) fn process(&mut self, stmt: &mut Statement) {
        let root = stmt.root;
        self.process_node(&mut stmt.tree, root);
    }
}
