//! Error type.

use std::fmt;

/// Errors raised while parsing or formatting.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SqlParseError {
    /// Nesting went deeper than the configured
    /// [`Limits::max_depth`](crate::grouping::Limits), which the variant
    /// carries (100 by default).
    MaxDepth(usize),
    /// A token list was longer than the configured
    /// [`Limits::max_tokens`](crate::grouping::Limits), which the variant
    /// carries (10,000 by default).
    MaxTokens(usize),
    /// Grouping recursed past a fixed ceiling
    /// ([`MAX_RECURSION`](crate::grouping::MAX_RECURSION), or
    /// [`MAX_BLOCK_RECURSION`](crate::grouping::MAX_BLOCK_RECURSION) for
    /// nested `BEGIN` blocks). Python reports its interpreter recursion
    /// limit the same way: "Maximum recursion depth exceeded".
    Recursion,
    /// A custom lexer rule or a `match_regex` pattern did not compile. The
    /// string is the regex engine's message.
    InvalidPattern(String),
    /// A formatting option had an invalid value.
    InvalidOption(String),
    /// The requested feature exists in the API but has no implementation,
    /// mirroring Python's `NotImplementedError` (e.g. `right_margin`).
    NotImplemented(&'static str),
}

impl fmt::Display for SqlParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SqlParseError::MaxDepth(n) => write!(f, "Maximum grouping depth exceeded ({n})."),
            SqlParseError::MaxTokens(n) => write!(f, "Maximum number of tokens exceeded ({n})."),
            SqlParseError::Recursion => f.write_str("Maximum recursion depth exceeded"),
            SqlParseError::InvalidPattern(msg) => write!(f, "invalid pattern: {msg}"),
            SqlParseError::InvalidOption(msg) => f.write_str(msg),
            SqlParseError::NotImplemented(what) => write!(f, "{what} is not implemented"),
        }
    }
}

impl std::error::Error for SqlParseError {}

/// Result alias.
pub type Result<T> = std::result::Result<T, SqlParseError>;
