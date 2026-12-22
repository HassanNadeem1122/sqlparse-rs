//! Port of upstream tests/test_utils.py.

use sqlparse_rs::sql::remove_quotes;
use sqlparse_rs::utils::split_unquoted_newlines;

#[test]
fn test_remove_quotes() {
    // Not ported: the (None, None) case; Rust's remove_quotes takes &str.
    for (value, expected) in [("'foo'", "foo"), ("\"foo\"", "foo"), ("`foo`", "foo")] {
        assert_eq!(remove_quotes(value), expected, "case {value:?}");
    }
}

#[test]
fn test_split_unquoted_newlines() {
    let cases: &[(&str, &[&str])] = &[
        ("", &[""]),
        ("select 1", &["select 1"]),
        ("a\nb\r\nc\rd", &["a", "b", "c", "d"]),
        ("a\n", &["a", ""]),
        // newlines inside quoted strings are kept
        ("select 'a\nb'\nfrom t", &["select 'a\nb'", "from t"]),
        ("select \"a\r\nb\"\nfrom t", &["select \"a\r\nb\"", "from t"]),
        // escaped quotes don't end a string
        ("'a\\'\nb'\nc", &["'a\\'\nb'", "c"]),
        ("\"a\\\"\nb\"\nc", &["\"a\\\"\nb\"", "c"]),
        // the other quote character doesn't end a string
        ("'a\"\nb'\nc", &["'a\"\nb'", "c"]),
        // an unterminated quote is plain text
        ("a'b\nc", &["a'b", "c"]),
        ("a\"b\nc", &["a\"b", "c"]),
        // a backslash before a newline doesn't escape it
        ("'a\\\nb'\nc", &["'a\\", "b'", "c"]),
    ];
    for (text, expected) in cases {
        assert_eq!(split_unquoted_newlines(text), *expected, "case {text:?}");
    }
}
