//! Token-stream filters (`filters/tokens.py`).

use std::borrow::Cow;

use crate::tokens::TokenType as T;
use crate::utils::{py_capitalize, py_len, py_lower, py_prefix, py_strip, py_upper};

/// Case conversion used by `keyword_case` and `identifier_case`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// Upper case: `select` becomes `SELECT`.
    Upper,
    /// Lower case: `SELECT` becomes `select`.
    Lower,
    /// First character upper case, the rest lower case: `select` becomes `Select`.
    Capitalize,
}

impl Case {
    /// Parse `"upper"`, `"lower"` or `"capitalize"`.
    pub fn parse(s: &str) -> Option<Case> {
        match s {
            "upper" => Some(Case::Upper),
            "lower" => Some(Case::Lower),
            "capitalize" => Some(Case::Capitalize),
            _ => None,
        }
    }

    /// Convert `s` to this case, as Python's `str.upper`, `str.lower` and `str.capitalize` do.
    pub fn apply(self, s: &str) -> String {
        match self {
            Case::Upper => py_upper(s),
            Case::Lower => py_lower(s),
            Case::Capitalize => py_capitalize(s),
        }
    }
}

/// A filter over `(type, value)` pairs.
#[derive(Clone, Debug)]
pub enum TokenFilter {
    /// `KeywordCaseFilter`: any `Keyword.*` token.
    KeywordCase(Case),
    /// `IdentifierCaseFilter`: exact `Name` or `String.Symbol`, unless the
    /// value starts with a double quote.
    IdentifierCase(Case),
    /// `TruncateStringFilter`.
    TruncateStrings {
        /// Longest string content to keep, in characters; longer strings are cut to this length.
        width: usize,
        /// Text appended to a cut string, e.g. `[...]`.
        chr: String,
    },
}

impl TokenFilter {
    pub(crate) fn apply<'a>(&self, ttype: T, value: Cow<'a, str>) -> Cow<'a, str> {
        match self {
            TokenFilter::KeywordCase(case) => {
                if ttype.is_a(T::Keyword) {
                    Cow::Owned(case.apply(&value))
                } else {
                    value
                }
            }
            TokenFilter::IdentifierCase(case) => {
                if matches!(ttype, T::Name | T::StringSymbol) && !py_strip(&value).starts_with('"') {
                    Cow::Owned(case.apply(&value))
                } else {
                    value
                }
            }
            TokenFilter::TruncateStrings { width, chr } => {
                if ttype != T::StringSingle {
                    return value;
                }
                let (inner, quote) = if value.starts_with("''") {
                    (py_slice(&value, 2, 2), "''")
                } else {
                    (py_slice(&value, 1, 1), "'")
                };
                if py_len(inner) > *width {
                    Cow::Owned(format!("{quote}{}{chr}{quote}", py_prefix(inner, *width)))
                } else {
                    value
                }
            }
        }
    }
}

/// Python `s[front:-back]` by code points (empty if it would cross).
fn py_slice(s: &str, front: usize, back: usize) -> &str {
    let n = py_len(s);
    if front + back >= n {
        return "";
    }
    let start = s.char_indices().nth(front).map_or(s.len(), |x| x.0);
    let end = s.char_indices().nth(n - back).map_or(s.len(), |x| x.0);
    &s[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices() {
        assert_eq!(py_slice("'abc'", 1, 1), "abc");
        assert_eq!(py_slice("''", 1, 1), "");
        assert_eq!(py_slice("'", 1, 1), "");
    }
}
