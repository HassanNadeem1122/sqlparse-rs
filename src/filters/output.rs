//! Output filters (`filters/output.py`): wrap SQL in a Python or PHP
//! string assignment.

use crate::sql::{NodeId, Statement};
use crate::tokens::TokenType as T;
use crate::utils::{py_len, py_splitlines, py_strip};

/// Target language for [`OutputFilter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputLanguage {
    /// Python: `sql = '...'`, in parentheses when the SQL spans several lines.
    Python,
    /// PHP: `$sql = "...";`, continued with `$sql .= "...";` for each further line.
    Php,
}

/// Turns each statement into `sql = '...'` (Python) or `$sql = "...";`
/// (PHP). Numbered `sql2`, `sql3`, ... for later statements.
pub struct OutputFilter {
    lang: OutputLanguage,
    varname: String,
    count: usize,
}

impl OutputFilter {
    /// Create a filter that assigns to the variable `sql` (`$sql` in PHP).
    pub fn new(lang: OutputLanguage) -> OutputFilter {
        OutputFilter::with_varname(lang, "sql")
    }

    /// Create a filter that assigns to `varname`; PHP gets a `$` in front.
    pub fn with_varname(lang: OutputLanguage, varname: &str) -> OutputFilter {
        let prefix = if lang == OutputLanguage::Php { "$" } else { "" };
        OutputFilter { lang, varname: format!("{prefix}{varname}"), count: 0 }
    }

    pub(crate) fn process(&mut self, stmt: &mut Statement) {
        self.count += 1;
        let varname = if self.count > 1 { format!("{}{}", self.varname, self.count) } else { self.varname.clone() };
        let text = stmt.to_string();
        let has_nl = py_splitlines(py_strip(&text)).len() > 1;
        let root = stmt.root;
        let stream: Vec<NodeId> = stmt.tree.children(root).to_vec();
        let new = match self.lang {
            OutputLanguage::Python => self.python(stmt, &stream, &varname, has_nl),
            OutputLanguage::Php => self.php(stmt, &stream, &varname, has_nl),
        };
        let mut ids = Vec::with_capacity(new.len());
        for (tt, v) in new {
            ids.push(stmt.tree.new_token(tt, v));
        }
        // `stmt.tokens = generator`: new leaves, parent not set.
        *stmt.tree.children_mut(root) = ids;
    }

    fn python(&self, stmt: &mut Statement, stream: &[NodeId], varname: &str, has_nl: bool) -> Vec<(T, String)> {
        let mut out: Vec<(T, String)> = Vec::new();
        if self.count > 1 {
            out.push((T::Whitespace, "\n".into()));
        }
        out.push((T::Name, varname.into()));
        out.push((T::Whitespace, " ".into()));
        out.push((T::Operator, "=".into()));
        out.push((T::Whitespace, " ".into()));
        if has_nl {
            out.push((T::Operator, "(".into()));
        }
        out.push((T::Text, "'".into()));
        for &tok in stream {
            let t = &stmt.tree;
            let value = t.value(tok);
            if t.is_ws(tok) && value.contains('\n') {
                out.push((T::Text, " '".into()));
                out.push((T::Whitespace, "\n".into()));
                out.push((T::Whitespace, " ".repeat(py_len(varname) + 4)));
                out.push((T::Text, "'".into()));
                let after = value.split_once('\n').map_or("", |x| x.1);
                if !after.is_empty() {
                    out.push((T::Whitespace, after.to_string()));
                }
                continue;
            }
            // Escape backslashes before quotes (GHSA-3496-9g83-7v6x).
            let escaped = value.replace('\\', "\\\\").replace('\'', "\\'");
            stmt.tree.set_value(tok, escaped.clone());
            out.push((T::Text, escaped));
        }
        out.push((T::Text, "'".into()));
        if has_nl {
            out.push((T::Operator, ")".into()));
        }
        out
    }

    fn php(&self, stmt: &mut Statement, stream: &[NodeId], varname: &str, has_nl: bool) -> Vec<(T, String)> {
        let mut out: Vec<(T, String)> = Vec::new();
        if self.count > 1 {
            out.push((T::Whitespace, "\n".into()));
        }
        out.push((T::Name, varname.into()));
        out.push((T::Whitespace, " ".into()));
        if has_nl {
            out.push((T::Whitespace, " ".into()));
        }
        out.push((T::Operator, "=".into()));
        out.push((T::Whitespace, " ".into()));
        out.push((T::Text, "\"".into()));
        for &tok in stream {
            let t = &stmt.tree;
            let value = t.value(tok);
            if t.is_ws(tok) && value.contains('\n') {
                out.push((T::Text, " \";".into()));
                out.push((T::Whitespace, "\n".into()));
                out.push((T::Name, varname.into()));
                out.push((T::Whitespace, " ".into()));
                out.push((T::Operator, ".=".into()));
                out.push((T::Whitespace, " ".into()));
                out.push((T::Text, "\"".into()));
                let after = value.split_once('\n').map_or("", |x| x.1);
                if !after.is_empty() {
                    out.push((T::Whitespace, after.to_string()));
                }
                continue;
            }
            // Backslashes first, then quotes; `$` last because PHP
            // interpolates it inside double-quoted strings.
            let escaped = value.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
            stmt.tree.set_value(tok, escaped.clone());
            out.push((T::Text, escaped));
        }
        out.push((T::Text, "\"".into()));
        out.push((T::Punctuation, ";".into()));
        out
    }
}
