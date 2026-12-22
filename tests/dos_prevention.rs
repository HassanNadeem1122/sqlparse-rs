//! Port of upstream tests/test_dos_prevention.py.
//! Tests for DoS prevention mechanisms in sqlparse.

use std::time::Instant;

use sqlparse_rs::{Case, FormatOptions, SqlParseError};

fn assert_err_contains<T: std::fmt::Debug>(r: Result<T, SqlParseError>, needle: &str) {
    match r {
        Err(e) => {
            let msg = e.to_string();
            assert!(msg.contains(needle), "error {msg:?} does not contain {needle:?}");
        }
        Ok(v) => panic!("expected SqlParseError matching {needle:?}, got Ok({v:?})"),
    }
}

/// Test that parsing a large list of tuples raises SQLParseError.
#[test]
fn test_large_tuple_list_performance() {
    // Generate SQL with many tuples (like Django composite primary key queries)
    let mut sql = String::from(
        r#"
        SELECT "composite_pk_comment"."tenant_id", "composite_pk_comment"."comment_id"
        FROM "composite_pk_comment"
        WHERE ("composite_pk_comment"."tenant_id", "composite_pk_comment"."comment_id") IN ("#,
    );
    // Generate 5000 tuples - this should trigger MAX_GROUPING_TOKENS
    let tuples: Vec<String> = (1..5001).map(|i| format!("(1, {i})")).collect();
    sql += &tuples.join(", ");
    sql += ")";

    // Should raise SQLParseError due to token limit
    let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
    assert_err_contains(sqlparse_rs::format(&sql, &opts), "Maximum number of tokens exceeded");
}

/// Test that deeply nested groups raise SQLParseError.
#[test]
fn test_deeply_nested_groups_limited() {
    let sql = format!("SELECT {}1{}", "(".repeat(200), ")".repeat(200));
    let opts = FormatOptions { reindent: true, ..Default::default() };
    assert_err_contains(sqlparse_rs::format(&sql, &opts), "Maximum grouping depth exceeded");
}

/// Test that very large token lists raise SQLParseError.
#[test]
fn test_very_large_token_list_limited() {
    // More than MAX_GROUPING_TOKENS
    let identifiers: Vec<String> = (0..15000).map(|i| format!("col{i}")).collect();
    let sql = format!("SELECT {} FROM table1", identifiers.join(", "));
    let opts = FormatOptions { reindent: true, ..Default::default() };
    assert_err_contains(sqlparse_rs::format(&sql, &opts), "Maximum number of tokens exceeded");
}

/// Reaching MAX_GROUPING_DEPTH must not require multi-second CPU.
#[test]
fn test_nested_paren_within_cap_under_1s() {
    let sql = format!("SELECT {}1{}", "(".repeat(1000), ")".repeat(1000));
    let t0 = Instant::now();
    assert_err_contains(sqlparse_rs::parse(&sql), "Maximum grouping depth");
    let dt = t0.elapsed().as_secs_f64();
    assert!(dt < 1.0, "parse took {dt:.2}s, expected sub-second");
}

/// Same invariant as nested parentheses, exercised via CASE WHEN.
#[test]
fn test_nested_case_within_cap_under_1s() {
    let mut case = String::from("1");
    for i in 0..400 {
        case = format!("CASE WHEN x={i} THEN {case} ELSE NULL END");
    }
    let sql = format!("SELECT {case} FROM t");
    let t0 = Instant::now();
    assert_err_contains(sqlparse_rs::parse(&sql), "Maximum grouping depth");
    let dt = t0.elapsed().as_secs_f64();
    assert!(dt < 1.0, "parse took {dt:.2}s, expected sub-second");
}

/// Test that normal SQL still works correctly after DoS protections.
#[test]
fn test_normal_sql_still_works() {
    let sql = "
        SELECT u.id, u.name, p.title
        FROM users u
        JOIN posts p ON u.id = p.user_id
        WHERE u.active = 1
        AND p.published_at > '2023-01-01'
        ORDER BY p.published_at DESC
        ";
    let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
    let result = sqlparse_rs::format(sql, &opts).unwrap();
    // Upstream checks only that the keywords are present, which the input
    // already satisfies. Compare with Python's full output.
    assert_eq!(
        result,
        "\nSELECT u.id,\n       u.name,\n       p.title\nFROM users u\nJOIN posts p ON u.id = p.user_id\n\
         WHERE u.active = 1\n  AND p.published_at > '2023-01-01'\nORDER BY p.published_at DESC"
    );
}

/// Test that reasonable-sized tuple lists still work correctly.
#[test]
fn test_reasonable_tuple_list_works() {
    let mut sql = String::from(
        "
        SELECT id FROM table1
        WHERE (col1, col2) IN (",
    );
    // 100 tuples should work fine
    let tuples: Vec<String> = (1..101).map(|i| format!("({i}, {})", i * 2)).collect();
    sql += &tuples.join(", ");
    sql += ")";
    let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
    let result = sqlparse_rs::format(&sql, &opts).unwrap();
    // Upstream checks for substrings the input already contains. Pin the
    // shape of Python's output: its start, its end, its size and line count.
    assert!(result.starts_with("\nSELECT id\nFROM table1\nWHERE (col1,\n       col2) IN ((1,\n   "), "{result:.80}");
    assert!(result.ends_with("                                   200))"));
    assert_eq!((result.len(), result.matches('\n').count()), (33476, 104));
}

/// format() must not be quadratic on many unterminated quotes
/// (GHSA-3r5h-5jcg-gmgg).
#[test]
fn test_unterminated_quotes_format_under_1s() {
    for sql in ["\"\\".repeat(20000), "'\\".repeat(20000)] {
        let t0 = Instant::now();
        sqlparse_rs::format(&sql, &FormatOptions::default()).unwrap();
        let dt = t0.elapsed().as_secs_f64();
        assert!(dt < 1.0, "format took {dt:.2}s, expected sub-second");
    }
}
