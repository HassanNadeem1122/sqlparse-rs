//! Statement splitter: cuts the token stream into statements.
//!
//! Port of `sqlparse/engine/statement_splitter.py`. It tracks parenthesis
//! depth and BEGIN/END, IF/END IF, LOOP/END LOOP style blocks so that a
//! semicolon inside a procedure body does not end the statement.

use crate::tokens::TokenType as T;
use crate::utils::py_split_ws;

#[derive(Default)]
pub(crate) struct StatementSplitter {
    block_stack: Vec<&'static str>,
    parenthesis_level: usize,
    unconfirmed_start: Option<&'static str>,
    is_create: bool,
    seen_begin: bool,
    consume_ws: bool,
    level: i64,
}

fn block_name(unified: &str) -> &'static str {
    match unified {
        "FOR" => "FOR",
        "WHILE" => "WHILE",
        "LOOP" => "LOOP",
        "IF" => "IF",
        "CASE" => "CASE",
        _ => "",
    }
}

impl StatementSplitter {
    fn reset(&mut self) {
        *self = StatementSplitter::default();
    }

    fn handle_nested_block(&mut self, unified: &str) -> Option<i64> {
        match unified {
            "FOR" | "WHILE" => {
                self.unconfirmed_start = Some(block_name(unified));
                return Some(0);
            }
            "LOOP" | "DO" => {
                if let Some(s @ ("FOR" | "WHILE")) = self.unconfirmed_start {
                    self.block_stack.push(s);
                    self.unconfirmed_start = None;
                    return Some(1);
                }
                if unified == "LOOP" {
                    self.block_stack.push("LOOP");
                    return Some(1);
                }
            }
            _ => {}
        }
        if unified == "IF" || unified == "CASE" {
            self.block_stack.push(block_name(unified));
            return Some(1);
        }
        None
    }

    fn top_is(&self, names: &[&str]) -> bool {
        self.block_stack.last().is_some_and(|t| names.contains(t))
    }

    fn handle_closing_keyword(&mut self, unified: &str) -> i64 {
        let want: &[&str] = match unified {
            "END IF" => &["IF"],
            "END FOR" => &["FOR"],
            "END WHILE" => &["WHILE"],
            "END LOOP" => &["LOOP", "FOR", "WHILE"],
            "END CASE" => &["CASE"],
            "END" => {
                self.block_stack.pop();
                return -1;
            }
            _ => return 0,
        };
        if self.top_is(want) {
            self.block_stack.pop();
            return -1;
        }
        0
    }

    fn change_splitlevel(&mut self, ttype: T, value: &str) -> i64 {
        if ttype == T::Punctuation && value == ";" {
            self.unconfirmed_start = None;
            if self.seen_begin {
                self.seen_begin = false;
                if self.top_is(&["BEGIN"]) {
                    self.block_stack.pop();
                    return -1;
                }
            }
            return 0;
        }
        if ttype == T::Punctuation && value == "(" {
            self.parenthesis_level += 1;
            return 1;
        } else if ttype == T::Punctuation && value == ")" {
            self.parenthesis_level = self.parenthesis_level.saturating_sub(1);
            return -1;
        } else if !ttype.is_a(T::Keyword) {
            return 0;
        }

        let unified = crate::sql::py_upper(value);

        if ttype == T::KeywordDDL && unified.starts_with("CREATE") {
            self.is_create = true;
            return 0;
        }

        if unified == "DECLARE" && self.is_create && self.block_stack.is_empty() {
            self.block_stack.push("DECLARE");
            return 1;
        }

        if unified == "BEGIN" {
            self.seen_begin = true;
            if self.top_is(&["DECLARE"]) {
                self.block_stack.pop();
                self.block_stack.push("BEGIN");
                return 0;
            }
            self.block_stack.push("BEGIN");
            return 1;
        }

        // Issue826: a transaction keyword right after BEGIN makes it a
        // transaction statement, not a block. (`ttype is T.Name` can't
        // happen here since Name isn't a Keyword, but Python checks it.)
        if self.seen_begin
            && (ttype == T::Keyword || ttype == T::Name)
            && matches!(
                unified.as_str(),
                "TRANSACTION" | "WORK" | "TRAN" | "DISTRIBUTED" | "DEFERRED" | "IMMEDIATE" | "EXCLUSIVE"
            )
        {
            self.seen_begin = false;
            if self.top_is(&["BEGIN"]) {
                self.block_stack.pop();
                return -1;
            }
            return 0;
        }

        if self.block_stack.contains(&"BEGIN") {
            if let Some(res) = self.handle_nested_block(&unified) {
                return res;
            }
        }

        self.handle_closing_keyword(&unified)
    }

    /// Feed one token. Returns `true` if the *previous* statement is
    /// complete and must be emitted before this token is appended.
    pub(crate) fn feed(&mut self, ttype: T, value: &str) -> bool {
        // EOS_TTYPE = (T.Whitespace, T.Comment.Single): exact matches, so a
        // newline ends the wait for trailing whitespace.
        let mut flush = false;
        if self.consume_ws && !(ttype == T::Whitespace || ttype == T::CommentSingle) {
            flush = true;
            self.reset();
        }

        self.level += self.change_splitlevel(ttype, value);

        if ttype == T::Punctuation && value == ";" {
            self.seen_begin = false;
            if self.level <= 0 && !self.block_stack.contains(&"BEGIN") {
                self.consume_ws = true;
            }
        } else if ttype == T::Keyword && py_split_ws(value).next() == Some("GO") {
            self.consume_ws = true;
        } else if !matches!(ttype, T::Whitespace | T::Newline | T::CommentSingle | T::CommentMultiline)
            && !(ttype == T::Keyword && crate::sql::py_upper(value) == "BEGIN")
        {
            self.seen_begin = false;
        }
        flush
    }
}

/// Split a token stream into statements, each a list of `(type, value)`.
/// Mirrors `StatementSplitter.process`, including dropping a trailing
/// statement that is only whitespace.
pub(crate) fn split_tokens<V: AsRef<str>>(tokens: impl IntoIterator<Item = (T, V)>) -> Vec<Vec<(T, V)>> {
    let mut sp = StatementSplitter::default();
    let mut out = Vec::new();
    let mut cur: Vec<(T, V)> = Vec::new();
    for (tt, v) in tokens {
        if sp.feed(tt, v.as_ref()) {
            out.push(std::mem::take(&mut cur));
        }
        cur.push((tt, v));
    }
    if !cur.is_empty() && !cur.iter().all(|(tt, _)| tt.is_a(T::Whitespace)) {
        out.push(cur);
    }
    out
}
