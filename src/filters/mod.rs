//! Formatting filters.
//!
//! Python sqlparse runs filters at three stages: on the raw token stream
//! (`preprocess`), on each grouped statement (`stmtprocess`), and on the
//! finished statement (`postprocess`). The same split is kept here.

mod aligned_indent;
mod others;
mod output;
mod reindent;
mod tokens;

pub use aligned_indent::AlignedIndentFilter;
pub use others::{
    SpacesAroundOperatorsFilter, StripCommentsFilter, StripTrailingSemicolonFilter, StripWhitespaceFilter,
};
pub use output::{OutputFilter, OutputLanguage};
pub use reindent::{ReindentFilter, ReindentOptions};
pub use tokens::{Case, TokenFilter};

pub(crate) use others::serialize_unicode;

/// Build [`ReindentOptions`] from validated formatter options.
pub(crate) fn reindent_options(
    chr: char,
    width: usize,
    indent_after_first: bool,
    indent_columns: bool,
    wrap_after: usize,
    comma_first: bool,
    compact: bool,
) -> ReindentOptions {
    ReindentOptions { width, chr, wrap_after, n: "\n".into(), comma_first, indent_after_first, indent_columns, compact }
}

use crate::error::Result;
use crate::sql::Statement;

/// A statement-level filter.
pub enum StmtFilter {
    SpacesAroundOperators(SpacesAroundOperatorsFilter),
    StripComments(StripCommentsFilter),
    StripWhitespace(StripWhitespaceFilter),
    StripTrailingSemicolon(StripTrailingSemicolonFilter),
    Reindent(ReindentFilter),
    AlignedIndent(AlignedIndentFilter),
    /// Python's `RightMarginFilter.process` raises `NotImplementedError`.
    RightMargin(usize),
}

impl StmtFilter {
    pub(crate) fn process(&mut self, stmt: &mut Statement) -> Result<()> {
        match self {
            StmtFilter::SpacesAroundOperators(f) => f.process(stmt),
            StmtFilter::StripComments(f) => f.process(stmt),
            StmtFilter::StripWhitespace(f) => f.process(stmt),
            StmtFilter::StripTrailingSemicolon(f) => f.process(stmt),
            StmtFilter::Reindent(f) => f.process(stmt),
            StmtFilter::AlignedIndent(f) => f.process(stmt),
            StmtFilter::RightMargin(_) => return Err(crate::error::SqlParseError::NotImplemented("right_margin")),
        }
        Ok(())
    }
}
