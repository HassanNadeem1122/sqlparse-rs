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
use crate::sql::{NodeId, Statement, Tree};

/// Python's `_next_token`, shared by both indent filters: the next split
/// keyword after `idx`, with `BETWEEN x AND y` passed over as one unit.
/// `find` returns the next split keyword after an index.
///
/// Python writes this as a recursion: on BETWEEN it calls itself for the
/// following keyword, and if that is AND, once more for the one after.
/// About 1,000 BETWEENs in a row exhaust Python's recursion limit
/// ("Maximum recursion depth exceeded"). This loop makes the same choices
/// with a counter in place of the call stack, so it has no such limit.
pub(crate) fn next_split_token(
    t: &Tree,
    idx: Option<usize>,
    find: impl Fn(Option<usize>) -> Option<(usize, NodeId)>,
) -> Option<(usize, NodeId)> {
    // BETWEENs seen whose following keyword has not been looked at yet.
    let mut open = 0usize;
    let mut idx = idx;
    loop {
        let found = find(idx);
        if let Some((tidx, tok)) = found {
            if t.normalized(tok) == "BETWEEN" {
                open += 1;
                idx = Some(tidx);
                continue;
            }
        }
        // `found` is what the innermost call returns. Hand it back through
        // the waiting BETWEENs: each either moves past an AND or passes
        // the result on unchanged.
        loop {
            if open == 0 {
                return found;
            }
            open -= 1;
            match found {
                Some((tidx, tok)) if t.normalized(tok) == "AND" => {
                    idx = Some(tidx);
                    break;
                }
                _ => {}
            }
        }
    }
}

/// A statement-level filter.
pub enum StmtFilter {
    /// Puts a space on each side of operators (`use_space_around_operators`).
    SpacesAroundOperators(SpacesAroundOperatorsFilter),
    /// Removes comments, keeping SQL hints (`strip_comments`).
    StripComments(StripCommentsFilter),
    /// Collapses runs of whitespace (`strip_whitespace`).
    StripWhitespace(StripWhitespaceFilter),
    /// Drops trailing whitespace and semicolons (Python `StripTrailingSemicolonFilter`).
    StripTrailingSemicolon(StripTrailingSemicolonFilter),
    /// Reindents, one clause per line (`reindent`).
    Reindent(ReindentFilter),
    /// Reindents with the clause keywords right-aligned (`reindent_aligned`).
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
