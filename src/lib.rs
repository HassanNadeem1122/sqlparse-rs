//! # sqlparse-rs
//!
//! A Rust port of [python-sqlparse](https://github.com/andialbrecht/sqlparse),
//! the non-validating SQL parser, splitter and formatter used by Django,
//! dbt and many other tools.
//!
//! The goal is output-for-output compatibility with Python sqlparse 0.6.1:
//! same tokens, same tree, same formatted text.
//!
//! ```
//! let sql = "select a, b from t where x = 1; select 2";
//!
//! // Split into statements.
//! assert_eq!(sqlparse_rs::split(sql), vec!["select a, b from t where x = 1;", "select 2"]);
//!
//! // Format.
//! let opts = sqlparse_rs::FormatOptions { reindent: true, keyword_case: Some(sqlparse_rs::Case::Upper), ..Default::default() };
//! let out = sqlparse_rs::format("select a, b from t where x = 1", &opts).unwrap();
//! assert_eq!(out, "SELECT a,\n       b\nFROM t\nWHERE x = 1");
//!
//! // Parse and walk the tree.
//! let stmts = sqlparse_rs::parse("select * from foo").unwrap();
//! assert_eq!(stmts[0].get_type(), "SELECT");
//! ```
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod error;
pub mod filters;
pub mod formatter;
pub mod grouping;
mod keywords_data;
pub mod lexer;
mod splitter;
pub mod sql;
pub mod tokens;
mod unicode_data;
pub mod utils;

pub use error::{Result, SqlParseError};
pub use filters::{Case, OutputLanguage};
pub use formatter::{format_with, FilterStack, FormatOptions};
pub use lexer::Lexer;
pub use sql::{Kind, Node, NodeId, Statement, Tree};
pub use tokens::TokenType;

/// Version of this crate. `sqlformat --version` prints it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The python-sqlparse release this crate reproduces.
pub const PYTHON_VERSION: &str = "0.6.1";

/// Keyword tables, as in Python's `sqlparse.keywords`.
pub mod keywords {
    pub use crate::keywords_data::*;
}

/// Parse `sql` into grouped statements (Python `sqlparse.parse`).
pub fn parse(sql: &str) -> Result<Vec<Statement>> {
    parse_with(Lexer::default_instance(), sql)
}

/// [`parse`] with a custom lexer.
pub fn parse_with(lexer: &Lexer, sql: &str) -> Result<Vec<Statement>> {
    let mut stack = FilterStack::new();
    stack.enable_grouping();
    let mut out = Vec::new();
    stack.run(lexer, sql, |s| {
        out.push(s);
        Ok(())
    })?;
    Ok(out)
}

/// Format `sql` (Python `sqlparse.format`).
pub fn format(sql: &str, options: &FormatOptions) -> Result<String> {
    format_with(Lexer::default_instance(), sql, options)
}

/// Split `sql` into statement strings (Python `sqlparse.split`).
#[must_use]
pub fn split(sql: &str) -> Vec<String> {
    split_with(Lexer::default_instance(), sql, false)
}

/// [`split`] with a custom lexer and the `strip_semicolon` option.
#[must_use]
pub fn split_with(lexer: &Lexer, sql: &str, strip_semicolon: bool) -> Vec<String> {
    let mut stack = FilterStack::new();
    if strip_semicolon {
        stack.stmtprocess.push(filters::StmtFilter::StripTrailingSemicolon(filters::StripTrailingSemicolonFilter));
    }
    let mut out = Vec::new();
    // Only grouping and the right-margin filter can fail, and neither runs.
    let result = stack.run(lexer, sql, |s| {
        out.push(utils::py_strip(&s.to_string()).to_string());
        Ok(())
    });
    debug_assert!(result.is_ok(), "split cannot fail: {result:?}");
    out
}

/// Tokenize `sql` into `(type, value)` pairs (Python `sqlparse.lexer.tokenize`).
#[must_use]
pub fn tokenize(sql: &str) -> Vec<(TokenType, &str)> {
    lexer::tokenize(sql)
}

/// Every Rust example in docs/GUIDE.md runs as a doctest, so the guide
/// can't drift from the code.
#[cfg(doctest)]
#[doc = include_str!("../docs/GUIDE.md")]
pub struct GuideDoctests;

/// The README's Rust example runs as a doctest too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
