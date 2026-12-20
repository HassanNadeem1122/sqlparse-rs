//! Formatting options and the filter stack they build
//! (`formatter.py` + `engine/filter_stack.py`).

use std::borrow::Cow;

use crate::error::{Result, SqlParseError};
use crate::filters::reindent_options;
use crate::filters::{
    serialize_unicode, AlignedIndentFilter, Case, OutputFilter, OutputLanguage, ReindentFilter,
    SpacesAroundOperatorsFilter, StmtFilter, StripCommentsFilter, StripWhitespaceFilter, TokenFilter,
};
use crate::grouping;
use crate::lexer::Lexer;
use crate::splitter::split_tokens;
use crate::sql::Statement;
use crate::tokens::TokenType;

/// Options for [`crate::format`]. Field names match Python's keyword
/// arguments. Start from `FormatOptions::default()` and set what you need.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatOptions {
    pub keyword_case: Option<Case>,
    pub identifier_case: Option<Case>,
    pub output_format: Option<OutputLanguage>,
    pub strip_comments: bool,
    pub use_space_around_operators: bool,
    pub strip_whitespace: bool,
    /// Truncate string literals longer than this (must be > 1).
    pub truncate_strings: Option<usize>,
    /// Suffix for truncated strings; defaults to `[...]`.
    pub truncate_char: Option<String>,
    pub indent_columns: bool,
    pub reindent: bool,
    pub reindent_aligned: bool,
    pub indent_after_first: bool,
    pub indent_tabs: bool,
    /// Indentation width; Python's default is 2.
    pub indent_width: Option<usize>,
    pub wrap_after: usize,
    pub comma_first: bool,
    pub compact: bool,
    /// Accepted for API parity; Python raises `NotImplementedError` when
    /// this is set, and so does this port.
    pub right_margin: Option<usize>,
}

impl FormatOptions {
    /// Shorthand for `reindent: true`.
    pub fn reindent() -> FormatOptions {
        FormatOptions { reindent: true, ..Default::default() }
    }
}

/// Options after `validate_options`: defaults filled in and implied
/// options switched on.
#[derive(Clone, Debug)]
pub struct ValidatedOptions {
    pub(crate) o: FormatOptions,
    pub(crate) indent_char: char,
    pub(crate) indent_width: usize,
    pub(crate) truncate_char: String,
}

/// Python `validate_options`.
pub fn validate_options(options: &FormatOptions) -> Result<ValidatedOptions> {
    let mut o = options.clone();
    if let Some(n) = o.truncate_strings {
        if n <= 1 {
            return Err(SqlParseError::InvalidOption(format!("Invalid value for truncate_strings: {n}")));
        }
    }
    if o.indent_columns {
        o.reindent = true;
    }
    if o.reindent || o.reindent_aligned {
        o.strip_whitespace = true;
    }
    let indent_char = if o.indent_tabs { '\t' } else { ' ' };
    let indent_width = o.indent_width.unwrap_or(2);
    if indent_width < 1 {
        return Err(SqlParseError::InvalidOption("indent_width requires a positive integer".into()));
    }
    if let Some(m) = o.right_margin {
        if m < 10 {
            return Err(SqlParseError::InvalidOption("right_margin requires an integer > 10".into()));
        }
    }
    let truncate_char = o.truncate_char.clone().unwrap_or_else(|| "[...]".into());
    Ok(ValidatedOptions { o, indent_char, indent_width, truncate_char })
}

/// The three filter stages plus the grouping switch.
pub struct FilterStack {
    pub(crate) preprocess: Vec<TokenFilter>,
    pub(crate) stmtprocess: Vec<StmtFilter>,
    pub(crate) postprocess: Vec<OutputFilter>,
    pub(crate) grouping: bool,
}

impl FilterStack {
    /// Empty stack (no grouping, no filters).
    pub fn new() -> FilterStack {
        FilterStack { preprocess: Vec::new(), stmtprocess: Vec::new(), postprocess: Vec::new(), grouping: false }
    }

    /// Turn on the grouping engine.
    pub fn enable_grouping(&mut self) {
        self.grouping = true;
    }

    /// Append a token-stream filter (Python `stack.preprocess.append`).
    pub fn add_preprocess(&mut self, f: TokenFilter) {
        self.preprocess.push(f);
    }

    /// Append a statement filter (Python `stack.stmtprocess.append`).
    pub fn add_stmtprocess(&mut self, f: StmtFilter) {
        self.stmtprocess.push(f);
    }

    /// Append an output filter (Python `stack.postprocess.append`).
    pub fn add_postprocess(&mut self, f: OutputFilter) {
        self.postprocess.push(f);
    }

    /// Python `build_filter_stack`.
    pub fn from_options(v: &ValidatedOptions) -> FilterStack {
        let o = &v.o;
        let mut s = FilterStack::new();
        if let Some(c) = o.keyword_case {
            s.preprocess.push(TokenFilter::KeywordCase(c));
        }
        if let Some(c) = o.identifier_case {
            s.preprocess.push(TokenFilter::IdentifierCase(c));
        }
        if let Some(width) = o.truncate_strings {
            s.preprocess.push(TokenFilter::TruncateStrings { width, chr: v.truncate_char.clone() });
        }
        if o.use_space_around_operators {
            s.grouping = true;
            s.stmtprocess.push(StmtFilter::SpacesAroundOperators(SpacesAroundOperatorsFilter));
        }
        if o.strip_comments {
            s.grouping = true;
            s.stmtprocess.push(StmtFilter::StripComments(StripCommentsFilter));
        }
        if o.strip_whitespace || o.reindent {
            s.grouping = true;
            s.stmtprocess.push(StmtFilter::StripWhitespace(StripWhitespaceFilter));
        }
        if o.reindent {
            s.grouping = true;
            s.stmtprocess.push(StmtFilter::Reindent(ReindentFilter::new(reindent_options(
                v.indent_char,
                v.indent_width,
                o.indent_after_first,
                o.indent_columns,
                o.wrap_after,
                o.comma_first,
                o.compact,
            ))));
        }
        if o.reindent_aligned {
            s.grouping = true;
            s.stmtprocess.push(StmtFilter::AlignedIndent(AlignedIndentFilter::new(v.indent_char)));
        }
        if let Some(m) = o.right_margin {
            s.grouping = true;
            s.stmtprocess.push(StmtFilter::RightMargin(m));
        }
        if let Some(lang) = o.output_format {
            s.postprocess.push(OutputFilter::new(lang));
        }
        s
    }

    /// Lex, split, group and filter `sql`, handing each finished statement
    /// to `sink`.
    pub fn run(&mut self, lexer: &Lexer, sql: &str, mut sink: impl FnMut(Statement) -> Result<()>) -> Result<()> {
        let raw = lexer.tokenize(sql);
        let stream: Vec<(TokenType, Cow<'_, str>)> = if self.preprocess.is_empty() {
            raw.into_iter().map(|(t, v)| (t, Cow::Borrowed(v))).collect()
        } else {
            raw.into_iter()
                .map(|(t, v)| {
                    let mut v = Cow::Borrowed(v);
                    for f in &self.preprocess {
                        v = f.apply(t, v);
                    }
                    (t, v)
                })
                .collect()
        };
        let has_output = !self.postprocess.is_empty();
        for chunk in split_tokens(stream) {
            let n = chunk.len();
            let mut stmt = Statement::from_tokens(chunk.iter().map(|(t, v)| (*t, v.as_ref())), n);
            if self.grouping {
                stmt.tree.limits = lexer.limits();
                grouping::group_statement(&mut stmt.tree, stmt.root)?;
            }
            for f in &mut self.stmtprocess {
                f.process(&mut stmt)?;
            }
            for f in &mut self.postprocess {
                f.process(&mut stmt);
            }
            // ReindentFilter looks at `str(self._last_stmt)` on the next
            // statement. With an output filter, Python's statement holds a
            // generator that serialization already used up, so it reads "".
            let ends_nl = !has_output && stmt.to_string().ends_with('\n');
            for f in &mut self.stmtprocess {
                if let StmtFilter::Reindent(r) = f {
                    r.last_stmt_ends_nl = Some(ends_nl);
                }
            }
            sink(stmt)?;
        }
        Ok(())
    }
}

impl Default for FilterStack {
    fn default() -> Self {
        FilterStack::new()
    }
}

/// `format()` with a given lexer.
pub fn format_with(lexer: &Lexer, sql: &str, options: &FormatOptions) -> Result<String> {
    let v = validate_options(options)?;
    let mut stack = FilterStack::from_options(&v);
    let mut out = String::with_capacity(sql.len() + sql.len() / 4);
    stack.run(lexer, sql, |stmt| {
        out.push_str(&serialize_unicode(&stmt.to_string()));
        Ok(())
    })?;
    Ok(out)
}
