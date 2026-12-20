//! Error type.

use std::fmt;

/// Errors raised while parsing or formatting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SqlParseError {
    /// Nesting went deeper than [`crate::grouping::MAX_GROUPING_DEPTH`].
    MaxDepth(usize),
    /// A token list was longer than [`crate::grouping::MAX_GROUPING_TOKENS`].
    MaxTokens(usize),
    /// Grouping recursed past [`crate::grouping::MAX_RECURSION`] (only
    /// reachable with `max_depth: None`). Python reports this as
    /// "Maximum recursion depth exceeded".
    Recursion,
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
            SqlParseError::InvalidOption(msg) => f.write_str(msg),
            SqlParseError::NotImplemented(what) => write!(f, "{what} is not implemented"),
        }
    }
}

impl std::error::Error for SqlParseError {}

/// Result alias.
pub type Result<T> = std::result::Result<T, SqlParseError>;
