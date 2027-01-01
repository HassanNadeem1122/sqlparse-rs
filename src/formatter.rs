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
use crate::splitter::StatementSplitter;
use crate::sql::Statement;
use crate::tokens::TokenType;

/// Options for [`crate::format`]. Field names match Python's keyword
/// arguments. Start from `FormatOptions::default()` and set what you need.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatOptions {
    /// Case for keywords: `select` becomes `SELECT` with [`Case::Upper`]. Default `None` (unchanged).
    pub keyword_case: Option<Case>,
    /// Case for identifiers; names that start with a double quote are left alone. Default `None` (unchanged).
    pub identifier_case: Option<Case>,
    /// Wrap the result in a Python or PHP string assignment such as `sql = '...'`. Default `None`.
    pub output_format: Option<OutputLanguage>,
    /// Remove comments, keeping SQL hints such as `/*+ ... */`. Default `false`.
    pub strip_comments: bool,
    /// Put a space on each side of operators and comparisons: `a+b` becomes `a + b`. Default `false`.
    pub use_space_around_operators: bool,
    /// Collapse runs of whitespace into single spaces. Default `false`; `reindent` and `reindent_aligned` turn it on.
    pub strip_whitespace: bool,
    /// Truncate string literals longer than this (must be > 1).
    pub truncate_strings: Option<usize>,
    /// Suffix for truncated strings; defaults to `[...]`.
    pub truncate_char: Option<String>,
    /// Indent columns by `indent_width`, not by the preceding keyword's length. Default `false`; turns on `reindent`.
    pub indent_columns: bool,
    /// Reindent each statement: one clause per line, lists aligned. Default `false`.
    pub reindent: bool,
    /// Reindent with the clause keywords (`SELECT`, `FROM`, `WHERE`, ...) right-aligned in a column. Default `false`.
    pub reindent_aligned: bool,
    /// With `reindent`, indent every line after the first of a statement, e.g. after `SELECT`. Default `false`.
    pub indent_after_first: bool,
    /// Indent with tabs instead of spaces. Default `false`.
    pub indent_tabs: bool,
    /// Indentation width; Python's default is 2.
    pub indent_width: Option<usize>,
    /// With `reindent`, column limit for wrapping comma-separated lists. Default `0`: every item on its own line.
    pub wrap_after: usize,
    /// With `reindent`, start list lines with the comma instead of ending them with it. Default `false`.
    pub comma_first: bool,
    /// With `reindent`, do not break `CASE` expressions before `WHEN`, `ELSE` and `END`. Default `false`.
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
    ///
    /// Statements are built, processed and handed over one at a time, as
    /// Python's generator pipeline does, so memory follows the largest
    /// statement and whatever `sink` keeps, not the whole input.
    pub fn run(&mut self, lexer: &Lexer, sql: &str, mut sink: impl FnMut(Statement) -> Result<()>) -> Result<()> {
        let FilterStack { preprocess, stmtprocess, postprocess, grouping } = self;
        let mut splitter = StatementSplitter::default();
        let mut current: Vec<(TokenType, Cow<'_, str>)> = Vec::new();
        let mut result = Ok(());
        lexer.tokenize_while(sql, |ttype, value| {
            let mut value = Cow::Borrowed(value);
            for f in preprocess.iter() {
                value = f.apply(ttype, value);
            }
            if splitter.feed(ttype, &value) {
                let tokens = std::mem::take(&mut current);
                result = finish_statement(lexer, *grouping, stmtprocess, postprocess, tokens, &mut sink);
            }
            current.push((ttype, value));
            result.is_ok()
        });
        result?;
        // A final statement that is only whitespace is dropped, as in Python.
        if !current.is_empty() && !current.iter().all(|(t, _)| t.is_a(TokenType::Whitespace)) {
            finish_statement(lexer, *grouping, stmtprocess, postprocess, current, &mut sink)?;
        }
        Ok(())
    }
}

/// Group and filter one statement's tokens and hand the result to `sink`.
fn finish_statement(
    lexer: &Lexer,
    grouping: bool,
    stmtprocess: &mut [StmtFilter],
    postprocess: &mut [OutputFilter],
    tokens: Vec<(TokenType, Cow<'_, str>)>,
    sink: &mut impl FnMut(Statement) -> Result<()>,
) -> Result<()> {
    let n = tokens.len();
    let mut stmt = Statement::from_tokens(tokens.iter().map(|(t, v)| (*t, v.as_ref())), n);
    drop(tokens);
    if grouping {
        stmt.tree.limits = lexer.limits();
        grouping::group_statement(&mut stmt.tree, stmt.root)?;
    }
    for f in stmtprocess.iter_mut() {
        f.process(&mut stmt)?;
    }
    for f in postprocess.iter_mut() {
        f.process(&mut stmt);
    }
    // ReindentFilter looks at `str(self._last_stmt)` on the next statement.
    // With an output filter, Python's statement holds a generator that
    // serialization already used up, so it reads "".
    if stmtprocess.iter().any(|f| matches!(f, StmtFilter::Reindent(_))) {
        let ends_nl = postprocess.is_empty() && stmt.tree.ends_with_newline(stmt.root);
        for f in stmtprocess.iter_mut() {
            if let StmtFilter::Reindent(r) = f {
                r.last_stmt_ends_nl = Some(ends_nl);
            }
        }
    }
    sink(stmt)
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
