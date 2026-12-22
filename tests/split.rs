//! Port of upstream tests/test_split.py.

use sqlparse_rs::utils::py_strip;

/// conftest `load_file`: read a fixture (utf-8) and strip it.
fn load_file(name: &str) -> String {
    let path = format!("{}/tests/files/{}", env!("CARGO_MANIFEST_DIR"), name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    py_strip(&text).to_string()
}

fn joined(stmts: &[sqlparse_rs::Statement]) -> String {
    stmts.iter().map(|q| q.to_string()).collect()
}

#[test]
fn test_split_semicolon() {
    let sql1 = "select * from foo;";
    let sql2 = "select * from foo where bar = 'foo;bar';";
    let stmts = sqlparse_rs::parse(&[sql1, sql2].concat()).unwrap();
    assert_eq!(stmts.len(), 2);
    assert_eq!(stmts[0].to_string(), sql1);
    assert_eq!(stmts[1].to_string(), sql2);
}

#[test]
fn test_split_backslash() {
    // Python's "select '\'; select '\'';" is "select ''; select '';" (\' is just ').
    let stmts = sqlparse_rs::parse("select ''; select '';").unwrap();
    assert_eq!(stmts.len(), 2);
}

#[test]
fn test_split_create_function() {
    for fname in ["function.sql", "function_psql.sql", "function_psql2.sql", "function_psql3.sql", "function_psql4.sql"]
    {
        let sql = load_file(fname);
        let stmts = sqlparse_rs::parse(&sql).unwrap();
        assert_eq!(stmts.len(), 1, "case {fname}");
        assert_eq!(stmts[0].to_string(), sql, "case {fname}");
    }
}

#[test]
fn test_split_dashcomments() {
    let sql = load_file("dashcomment.sql");
    let stmts = sqlparse_rs::parse(&sql).unwrap();
    assert_eq!(stmts.len(), 3);
    assert_eq!(joined(&stmts), sql);
}

#[test]
fn test_split_dashcomments_eol() {
    for s in
        ["select foo; -- comment\n", "select foo; -- comment\r", "select foo; -- comment\r\n", "select foo; -- comment"]
    {
        let stmts = sqlparse_rs::parse(s).unwrap();
        assert_eq!(stmts.len(), 1, "case {s:?}");
    }
}

#[test]
fn test_split_begintag() {
    let sql = load_file("begintag.sql");
    let stmts = sqlparse_rs::parse(&sql).unwrap();
    assert_eq!(stmts.len(), 3);
    assert_eq!(joined(&stmts), sql);
}

#[test]
fn test_split_begintag_2() {
    let sql = load_file("begintag_2.sql");
    let stmts = sqlparse_rs::parse(&sql).unwrap();
    assert_eq!(stmts.len(), 1);
    assert_eq!(joined(&stmts), sql);
}

#[test]
fn test_split_dropif() {
    let sql = "DROP TABLE IF EXISTS FOO;\n\nSELECT * FROM BAR;";
    let stmts = sqlparse_rs::parse(sql).unwrap();
    assert_eq!(stmts.len(), 2);
    assert_eq!(joined(&stmts), sql);
}

#[test]
fn test_split_comment_with_umlaut() {
    let sql = "select * from foo;\n-- Testing an umlaut: ä\nselect * from bar;";
    let stmts = sqlparse_rs::parse(sql).unwrap();
    assert_eq!(stmts.len(), 2);
    assert_eq!(joined(&stmts), sql);
}

#[test]
fn test_split_comment_end_of_line() {
    let sql = "select * from foo; -- foo\nselect * from bar;";
    let stmts = sqlparse_rs::parse(sql).unwrap();
    assert_eq!(stmts.len(), 2);
    assert_eq!(joined(&stmts), sql);
    // make sure the comment belongs to first query
    assert_eq!(stmts[0].to_string(), "select * from foo; -- foo\n");
}

#[test]
fn test_split_casewhen() {
    let sql = "SELECT case when val = 1 then 2 else null end as foo;\n\
               comment on table actor is 'The actor table.';";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
}

#[test]
fn test_split_casewhen_procedure() {
    // see issue580
    let stmts = sqlparse_rs::split(&load_file("casewhen_procedure.sql"));
    assert_eq!(stmts.len(), 2);
}

#[test]
fn test_split_cursor_declare() {
    let sql = "DECLARE CURSOR \"foo\" AS SELECT 1;\nSELECT 2;";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
}

#[test]
fn test_split_if_function() {
    // see issue 33
    // don't let IF as a function confuse the splitter
    let sql = "CREATE TEMPORARY TABLE tmp SELECT IF(a=1, a, b) AS o FROM one; SELECT t FROM two";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
}

#[test]
fn test_split_stream() {
    // Changed: parsestream(StringIO) generator -> parse(&str) Vec.
    let stmts = sqlparse_rs::parse("SELECT 1; SELECT 2;").unwrap();
    assert_eq!(stmts.len(), 2);
}

#[test]
fn test_split_encoding_parsestream() {
    // Changed: parsestream(StringIO) -> parse(&str); values are always &str in
    // Rust, so just check the first token's value.
    let stmts = sqlparse_rs::parse("SELECT 1; SELECT 2;").unwrap();
    assert_eq!(stmts[0].tokens()[0].value(), "SELECT");
}

#[test]
fn test_split_unicode_parsestream() {
    // Changed: parsestream(StringIO) -> parse(&str).
    let stmts = sqlparse_rs::parse("SELECT ö").unwrap();
    assert_eq!(stmts[0].to_string(), "SELECT ö");
}

#[test]
fn test_split_simple() {
    let stmts = sqlparse_rs::split("select * from foo; select * from bar;");
    assert_eq!(stmts.len(), 2);
    assert_eq!(stmts[0], "select * from foo;");
    assert_eq!(stmts[1], "select * from bar;");
}

#[test]
fn test_split_ignores_empty_newlines() {
    let stmts = sqlparse_rs::split("select foo;\nselect bar;\n");
    assert_eq!(stmts.len(), 2);
    assert_eq!(stmts[0], "select foo;");
    assert_eq!(stmts[1], "select bar;");
}

#[test]
fn test_split_quotes_with_new_line() {
    let stmts = sqlparse_rs::split("select \"foo\nbar\"");
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0], "select \"foo\nbar\"");

    // Python's "\b" is a backspace (U+0008).
    let stmts = sqlparse_rs::split("select 'foo\n\x08ar'");
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0], "select 'foo\n\x08ar'");
}

#[test]
fn test_split_mysql_handler_for() {
    // see issue581
    let stmts = sqlparse_rs::split(&load_file("mysql_handler.sql"));
    assert_eq!(stmts.len(), 2);
}

#[test]
fn test_split_strip_semicolon() {
    let cases: &[(&str, &[&str])] = &[
        ("select * from foo;", &["select * from foo"]),
        ("select * from foo", &["select * from foo"]),
        ("select * from foo; select * from bar;", &["select * from foo", "select * from bar"]),
        ("  select * from foo;\n\nselect * from bar;\n\n\n\n", &["select * from foo", "select * from bar"]),
        ("select * from foo\n\n;  bar", &["select * from foo", "bar"]),
    ];
    for (sql, expected) in cases {
        let stmts = sqlparse_rs::split_with(sqlparse_rs::Lexer::default_instance(), sql, true);
        assert_eq!(stmts.len(), expected.len(), "case {sql:?}");
        for (idx, expectation) in expected.iter().enumerate() {
            assert_eq!(stmts[idx], *expectation, "case {sql:?} idx {idx}");
        }
    }
}

#[test]
fn test_split_strip_semicolon_procedure() {
    let stmts = sqlparse_rs::split_with(sqlparse_rs::Lexer::default_instance(), &load_file("mysql_handler.sql"), true);
    assert_eq!(stmts.len(), 2);
    assert!(stmts[0].ends_with("end"));
    assert!(stmts[1].ends_with("end"));
}

#[test]
fn test_split_go() {
    // issue762
    for (sql, num) in
        [("USE foo;\nGO\nSELECT 1;\nGO", 4), ("SELECT * FROM foo;\nGO", 2), ("USE foo;\nGO 2\nSELECT 1;", 3)]
    {
        let stmts = sqlparse_rs::split(sql);
        assert_eq!(stmts.len(), num, "case {sql:?}");
    }
}

#[test]
fn test_split_multiple_case_in_begin() {
    // issue784
    let stmts = sqlparse_rs::split(&load_file("multiple_case_in_begin.sql"));
    assert_eq!(stmts.len(), 1);
}

#[test]
fn test_split_if_exists_in_begin_end() {
    // issue812
    // IF EXISTS should not be confused with control flow IF
    let sql = "CREATE TASK t1 AS
BEGIN
    CREATE OR REPLACE TABLE temp1;
    DROP TABLE IF EXISTS temp1;
END;
EXECUTE TASK t1;";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
    assert!(stmts[0].contains("CREATE TASK"));
    assert!(stmts[1].contains("EXECUTE TASK"));
}

#[test]
fn test_split_begin_end_semicolons() {
    // issue809
    // Semicolons inside BEGIN...END blocks should not split statements
    let sql = "WITH
FUNCTION meaning_of_life()
  RETURNS tinyint
  BEGIN
    DECLARE a tinyint DEFAULT CAST(6 as tinyint);
    DECLARE b tinyint DEFAULT CAST(7 as tinyint);
    RETURN a * b;
  END
SELECT meaning_of_life();";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 1);
    assert!(stmts[0].contains("WITH"));
    assert!(stmts[0].contains("SELECT meaning_of_life()"));
}

#[test]
fn test_split_begin_end_procedure() {
    // issue809
    // Test with CREATE PROCEDURE (BigQuery style)
    let sql = "CREATE OR REPLACE PROCEDURE mydataset.create_customer()
BEGIN
  DECLARE id STRING;
  SET id = GENERATE_UUID();
  INSERT INTO mydataset.customers (customer_id)
    VALUES(id);
  SELECT FORMAT(\"Created customer %s\", id);
END;";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 1);
    assert!(stmts[0].contains("CREATE OR REPLACE PROCEDURE"));
}

#[test]
fn test_split_begin_transaction() {
    // issue826
    // BEGIN TRANSACTION should not be treated as a block start
    let sql = r#"BEGIN TRANSACTION;
DELETE FROM "schema"."table_a" USING "table_a_temp" WHERE "schema"."table_a"."id" = "table_a_temp"."id";
INSERT INTO "schema"."table_a" SELECT * FROM "table_a_temp";
END TRANSACTION;"#;
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 4);
    assert_eq!(stmts[0], "BEGIN TRANSACTION;");
    assert!(stmts[1].starts_with("DELETE"));
    assert!(stmts[2].starts_with("INSERT"));
    assert_eq!(stmts[3], "END TRANSACTION;");
}

#[test]
fn test_split_begin_transaction_formatted() {
    // issue826
    // Test with formatted SQL (newlines between BEGIN and TRANSACTION)
    let sql = r#"BEGIN
TRANSACTION;
DELETE FROM "schema"."table_a" USING "table_a_temp" WHERE "schema"."table_a"."id" = "table_a_temp"."id";
INSERT INTO "schema"."table_a" SELECT * FROM "table_a_temp";
END
TRANSACTION;"#;
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 4);
    assert_eq!(stmts[0], "BEGIN\nTRANSACTION;");
    assert!(stmts[1].starts_with("DELETE"));
    assert!(stmts[2].starts_with("INSERT"));
    assert_eq!(stmts[3], "END\nTRANSACTION;");
}

#[test]
fn test_split_anonymous_begin_end_for() {
    // issue845 Case 1
    let sql = "
BEGIN
    SELECT 1;
    FOR R DO
        SELECT 1;
    END FOR;
END;
";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 1);
    assert!(stmts[0].contains("END FOR;"));
}

#[test]
fn test_split_anonymous_begin_end_case_inline() {
    // issue845 Case 2
    let sql = "
BEGIN
    SELECT 1;
    IF 1 THEN
        SELECT CASE WHEN 1 THEN 2 ELSE 3 END AS COUNT;
    ELSE
        SELECT 2;
    END IF;
END;
";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 1);
    assert!(stmts[0].contains("END AS COUNT;"));
}

#[test]
fn test_split_for_update_in_begin_end() {
    // Verify that FOR UPDATE / FOR SHARE inside a BEGIN ... END block do not break level balancing
    let sql = "
BEGIN
    SELECT * FROM foo FOR UPDATE;
    SELECT * FROM bar FOR SHARE;
END;
SELECT 3;
";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
    assert!(stmts[1].contains("SELECT 3;"));
}

#[test]
fn test_split_multiple_for_loops_in_begin_end() {
    // Verify that multiple sequential loops inside a BEGIN ... END block balance correctly
    let sql = "
BEGIN
    FOR x IN select_query LOOP
        SELECT 1;
    END LOOP;
    FOR y IN select_query LOOP
        SELECT 2;
    END LOOP;
END;
SELECT 3;
";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
    assert!(stmts[1].contains("SELECT 3;"));
}

#[test]
fn test_split_procedural_case_end_case() {
    // Verify that CASE closed by END CASE inside a BEGIN block balances correctly
    let sql = "
BEGIN
    CASE val
        WHEN 1 THEN SELECT 'one';
        WHEN 2 THEN SELECT 'two';
        ELSE SELECT 'other';
    END CASE;
END;
SELECT 3;
";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
    assert!(stmts[1].contains("SELECT 3;"));
}

#[test]
fn test_split_standalone_for_update() {
    // Verify that standalone FOR UPDATE statements split correctly
    let sql = "SELECT * FROM foo FOR UPDATE; SELECT 3;";
    let stmts = sqlparse_rs::split(sql);
    assert_eq!(stmts.len(), 2);
    assert_eq!(stmts[0], "SELECT * FROM foo FOR UPDATE;");
    assert_eq!(stmts[1], "SELECT 3;");
}
