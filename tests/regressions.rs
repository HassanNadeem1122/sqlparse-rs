//! Port of upstream `tests/test_regressions.py`.

use sqlparse_rs::{Case, FormatOptions, Kind, SqlParseError, TokenType, Tree};

fn file_path(name: &str) -> String {
    format!("{}/tests/files/{}", env!("CARGO_MANIFEST_DIR"), name)
}

/// Python text-mode reading: universal newlines (`\r\n`/`\r` -> `\n`).
fn universal_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// Read a UTF-8 fixture like Python's `open(path, encoding='utf-8').read()`.
fn read_utf8(name: &str) -> String {
    universal_newlines(&std::fs::read_to_string(file_path(name)).unwrap())
}

/// Minimal cp1251 decoder (ASCII + Cyrillic block, which is all the fixture
/// uses); other high bytes map to U+FFFD.
fn decode_cp1251(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x00..=0x7F => b as char,
            0xA8 => '\u{0401}',
            0xB8 => '\u{0451}',
            0xC0..=0xFF => char::from_u32(0x0410 + (b as u32 - 0xC0)).unwrap(),
            _ => '\u{FFFD}',
        })
        .collect()
}

/// conftest `load_file(name, encoding)`: read, decode, `.strip()`.
fn load_file_cp1251(name: &str) -> String {
    let raw = std::fs::read(file_path(name)).unwrap();
    universal_newlines(&decode_cp1251(&raw)).trim().to_string()
}

fn reindent() -> FormatOptions {
    FormatOptions { reindent: true, ..Default::default() }
}

fn fmt(sql: &str, opts: &FormatOptions) -> String {
    sqlparse_rs::format(sql, opts).unwrap()
}

#[test]
fn test_issue9() {
    // make sure where doesn't consume parenthesis
    let stmts = sqlparse_rs::parse("(where 1)").unwrap();
    let p = stmts[0].root();
    assert_eq!(p.kind(), Kind::Statement);
    assert_eq!(p.len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Parenthesis);
    let prt = p.tokens()[0];
    assert_eq!(prt.len(), 3);
    assert_eq!(prt.tokens()[0].ttype(), Some(TokenType::Punctuation));
    assert_eq!(prt.get(-1).unwrap().ttype(), Some(TokenType::Punctuation));
}

#[test]
fn test_issue13() {
    let parsed = sqlparse_rs::parse("select 'one';\nselect 'two\\'';\nselect 'three';").unwrap();
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[1].to_string().trim(), "select 'two\\'';");
}

#[test]
fn test_issue26() {
    // parse stand-alone comments
    for s in ["--hello", "-- hello", "--hello\n", "--", "--\n"] {
        let stmts = sqlparse_rs::parse(s).unwrap();
        let p = &stmts[0];
        assert_eq!(p.tokens().len(), 1, "case {s:?}");
        assert_eq!(p.tokens()[0].ttype(), Some(TokenType::CommentSingle), "case {s:?}");
    }
}

#[test]
fn test_issue34() {
    for value in ["create", "CREATE"] {
        let stmts = sqlparse_rs::parse("create").unwrap();
        // Python token_first() defaults: skip_ws=True, skip_cm=False
        let t = stmts[0].root().token_first(true, false).unwrap();
        assert!(t.match_(TokenType::KeywordDDL, &[value]), "case {value:?}");
    }
}

#[test]
fn test_issue35() {
    // missing space before LIMIT. Updated for #321
    let sql = fmt("select * from foo where bar = 1 limit 1", &reindent());
    assert_eq!(sql, ["select *", "from foo", "where bar = 1", "limit 1"].join("\n"));
}

#[test]
fn test_issue38() {
    let o = FormatOptions { strip_comments: true, ..Default::default() };
    assert_eq!(fmt("SELECT foo; -- comment", &o), "SELECT foo;");
    assert_eq!(fmt("/* foo */", &o), "");
}

#[test]
fn test_issue39() {
    let stmts = sqlparse_rs::parse("select user.id from user").unwrap();
    let p = &stmts[0];
    assert_eq!(p.tokens().len(), 7);
    let idt = p.tokens()[2];
    assert_eq!(idt.kind(), Kind::Identifier);
    assert_eq!(idt.len(), 3);
    assert!(idt.tokens()[0].match_(TokenType::Name, &["user"]));
    assert!(idt.tokens()[1].match_(TokenType::Punctuation, &["."]));
    assert!(idt.tokens()[2].match_(TokenType::Name, &["id"]));
}

#[test]
fn test_issue40() {
    // make sure identifier lists in subselects are grouped
    let stmts = sqlparse_rs::parse("SELECT id, name FROM (SELECT id, name FROM bar) as foo").unwrap();
    let p = stmts[0].root();
    assert_eq!(p.len(), 7);
    assert_eq!(p.tokens()[2].kind(), Kind::IdentifierList);
    let last = p.get(-1).unwrap();
    assert_eq!(last.kind(), Kind::Identifier);
    assert_eq!(last.get_name().as_deref(), Some("foo"));
    let sp = last.tokens()[0];
    assert_eq!(sp.tokens()[3].kind(), Kind::IdentifierList);
    // make sure that formatting works as expected
    let s = fmt("SELECT id ==  name FROM (SELECT id, name FROM bar)", &reindent());
    assert_eq!(s, ["SELECT id == name", "FROM", "  (SELECT id,", "          name", "   FROM bar)"].join("\n"));

    let s = fmt("SELECT id ==  name FROM (SELECT id, name FROM bar) as foo", &reindent());
    assert_eq!(s, ["SELECT id == name", "FROM", "  (SELECT id,", "          name", "   FROM bar) as foo"].join("\n"));
}

#[test]
fn test_issue78() {
    // the bug author provided this nice examples, let's use them!
    let sqls = [
        "select x.y::text as z from foo",
        "select x.y::text as \"z\" from foo",
        "select x.\"y\"::text as z from foo",
        "select x.\"y\"::text as \"z\" from foo",
        "select \"x\".y::text as z from foo",
        "select \"x\".y::text as \"z\" from foo",
        "select \"x\".\"y\"::text as z from foo",
        "select \"x\".\"y\"::text as \"z\" from foo",
    ];
    let funcs: [(&str, &str); 5] = [
        ("get_name", "z"),
        ("get_real_name", "y"),
        ("get_parent_name", "x"),
        ("get_alias", "z"),
        ("get_typecast", "text"),
    ];
    for s in sqls {
        let stmts = sqlparse_rs::parse(s).unwrap();
        let i = stmts[0].tokens()[2];
        assert_eq!(i.kind(), Kind::Identifier, "case {s:?}");
        for (func_name, result) in funcs {
            let got = match func_name {
                "get_name" => i.get_name(),
                "get_real_name" => i.get_real_name(),
                "get_parent_name" => i.get_parent_name(),
                "get_alias" => i.get_alias(),
                "get_typecast" => i.get_typecast(),
                _ => unreachable!(),
            };
            assert_eq!(got.as_deref(), Some(result), "case {s:?} / {func_name}");
        }
    }
}

#[test]
fn test_issue83() {
    let sql = "   CREATE OR REPLACE FUNCTION func_a(text)
                  RETURNS boolean  LANGUAGE plpgsql STRICT IMMUTABLE AS
                $_$
                BEGIN
                 ...
                END;
                $_$;

                CREATE OR REPLACE FUNCTION func_b(text)
                  RETURNS boolean  LANGUAGE plpgsql STRICT IMMUTABLE AS
                $_$
                BEGIN
                 ...
                END;
                $_$;

                ALTER TABLE..... ;";
    assert_eq!(sqlparse_rs::split(sql).len(), 3);
}

#[test]
fn test_comment_encoding_when_reindent() {
    // There was an UnicodeEncodeError in the reindent filter that
    // casted every comment followed by a keyword to str.
    let sql = "select foo -- Comment containing Ümläuts\nfrom bar";
    assert_eq!(fmt(sql, &reindent()), sql);
}

#[test]
fn test_parse_sql_with_binary() {
    // See https://github.com/andialbrecht/sqlparse/pull/88
    let digest = "\u{82}|\u{cb}\u{0e}\u{ea}\u{8a}plL4\u{a1}h\u{91}\u{f8}N{";
    let sql = format!("select * from foo where bar = '{digest}'");
    let formatted = fmt(&sql, &reindent());
    let tformatted = format!("select *\nfrom foo\nwhere bar = '{digest}'");
    assert_eq!(formatted, tformatted);
}

#[test]
fn test_dont_alias_keywords() {
    // The _group_left_right function had a bug where the check for the
    // left side wasn't handled correctly. In one case this resulted in
    // a keyword turning into an identifier.
    let stmts = sqlparse_rs::parse("FROM AS foo").unwrap();
    let p = &stmts[0];
    assert_eq!(p.tokens().len(), 5);
    assert_eq!(p.tokens()[0].ttype(), Some(TokenType::Keyword));
    assert_eq!(p.tokens()[2].ttype(), Some(TokenType::Keyword));
}

#[test]
fn test_format_accepts_encoding() {
    // issue20. The Rust API takes &str, so the `encoding` option has no
    // equivalent; the fixture is decoded from cp1251 by a local helper.
    let sql = load_file_cp1251("test_cp1251.sql");
    let formatted = fmt(&sql, &reindent());
    let tformatted = "insert into foo\nvalues (1); -- Песня про надежду";
    assert_eq!(formatted, tformatted);
}

#[test]
fn test_stream() {
    // Rust has no stream input; read the file into a String.
    let sql = read_utf8("stream.sql");
    let stmts = sqlparse_rs::parse(&sql).unwrap();
    assert_eq!(stmts[0].get_type(), "INSERT");
}

#[test]
fn test_issue90() {
    let sql = concat!(
        "UPDATE \"gallery_photo\" SET \"owner_id\" = 4018, \"deleted_at\" = NULL,",
        " \"width\" = NULL, \"height\" = NULL, \"rating_votes\" = 0,",
        " \"rating_score\" = 0, \"thumbnail_width\" = NULL,",
        " \"thumbnail_height\" = NULL, \"price\" = 1, \"description\" = NULL"
    );
    let formatted = fmt(sql, &reindent());
    let tformatted = [
        "UPDATE \"gallery_photo\"",
        "SET \"owner_id\" = 4018,",
        "    \"deleted_at\" = NULL,",
        "    \"width\" = NULL,",
        "    \"height\" = NULL,",
        "    \"rating_votes\" = 0,",
        "    \"rating_score\" = 0,",
        "    \"thumbnail_width\" = NULL,",
        "    \"thumbnail_height\" = NULL,",
        "    \"price\" = 1,",
        "    \"description\" = NULL",
    ]
    .join("\n");
    assert_eq!(formatted, tformatted);
}

#[test]
fn test_except_formatting() {
    let sql = "SELECT 1 FROM foo WHERE 2 = 3 EXCEPT SELECT 2 FROM bar WHERE 1 = 2";
    let tformatted =
        ["SELECT 1", "FROM foo", "WHERE 2 = 3", "EXCEPT", "SELECT 2", "FROM bar", "WHERE 1 = 2"].join("\n");
    assert_eq!(fmt(sql, &reindent()), tformatted);
}

#[test]
fn test_null_with_as() {
    let sql = "SELECT NULL AS c1, NULL AS c2 FROM t1";
    let tformatted = ["SELECT NULL AS c1,", "       NULL AS c2", "FROM t1"].join("\n");
    assert_eq!(fmt(sql, &reindent()), tformatted);
}

#[test]
fn test_issue190_open_file() {
    // Rust has no file-object input; read the file into a String.
    let sql = read_utf8("stream.sql");
    let stmts = sqlparse_rs::parse(&sql).unwrap();
    assert_eq!(stmts[0].get_type(), "INSERT");
}

#[test]
fn test_issue193_splitting_function() {
    let sql = "   CREATE FUNCTION a(x VARCHAR(20)) RETURNS VARCHAR(20)
                BEGIN
                 DECLARE y VARCHAR(20);
                 RETURN x;
                END;
                SELECT * FROM a.b;";
    assert_eq!(sqlparse_rs::split(sql).len(), 2);
}

#[test]
fn test_issue194_splitting_function() {
    let sql = "   CREATE FUNCTION a(x VARCHAR(20)) RETURNS VARCHAR(20)
                BEGIN
                 DECLARE y VARCHAR(20);
                 IF (1 = 1) THEN
                 SET x = y;
                 END IF;
                 RETURN x;
                END;
                SELECT * FROM a.b;";
    assert_eq!(sqlparse_rs::split(sql).len(), 2);
}

#[test]
fn test_issue186_get_type() {
    let stmts = sqlparse_rs::parse("-- comment\ninsert into foo").unwrap();
    assert_eq!(stmts[0].get_type(), "INSERT");
}

#[test]
fn test_issue212_py2unicode() {
    let mut tree = Tree::default();
    let t1 = tree.new_token(TokenType::String, "schöner ");
    let t2 = tree.new_token(TokenType::String, "bug");
    let token_list = tree.new_group(Kind::TokenList, vec![t1, t2]);
    assert_eq!(tree.to_string(token_list), "schöner bug");
}

#[test]
fn test_issue213_leadingws() {
    let o = FormatOptions { strip_whitespace: true, ..Default::default() };
    assert_eq!(fmt(" select * from foo", &o), "select * from foo");
}

#[test]
fn test_issue227_gettype_cte() {
    let select_stmt = sqlparse_rs::parse("SELECT 1, 2, 3 FROM foo;").unwrap();
    assert_eq!(select_stmt[0].get_type(), "SELECT");
    let with_stmt = sqlparse_rs::parse("WITH foo AS (SELECT 1, 2, 3)SELECT * FROM foo;").unwrap();
    assert_eq!(with_stmt[0].get_type(), "SELECT");
    let with2_stmt = sqlparse_rs::parse(
        "
        WITH foo AS (SELECT 1 AS abc, 2 AS def),
             bar AS (SELECT * FROM something WHERE x > 1)
        INSERT INTO elsewhere SELECT * FROM foo JOIN bar;",
    )
    .unwrap();
    assert_eq!(with2_stmt[0].get_type(), "INSERT");
}

#[test]
fn test_issue207_runaway_format() {
    let sql = "select 1 from (select 1 as one, 2 as two, 3 from dual) t0";
    let p = fmt(sql, &reindent());
    assert_eq!(
        p,
        ["select 1", "from", "  (select 1 as one,", "          2 as two,", "          3", "   from dual) t0",]
            .join("\n")
    );
}

#[test]
fn test_token_next_doesnt_ignore_skip_cm() {
    // Python: token_next(-1, skip_cm=True) (skip_ws defaults to True), which
    // scans from index 0. The Rust `token_next` takes a `usize` index, so -1
    // is not expressible; `token_first(skip_ws, skip_cm)` scans from index 0
    // with the same matcher and is the faithful equivalent.
    let stmts = sqlparse_rs::parse("--comment\nselect 1").unwrap();
    let tok = stmts[0].root().token_first(true, true).unwrap();
    assert_eq!(tok.value(), "select");
}

#[test]
fn test_issue284_as_grouping() {
    for s in ["SELECT x AS", "AS"] {
        let stmts = sqlparse_rs::parse(s).unwrap();
        assert_eq!(s, stmts[0].to_string(), "case {s:?}");
    }
}

#[test]
fn test_issue315_utf8_by_default() {
    // Make sure the lexer can handle utf-8 string by default correctly.
    // Upstream builds the digest from the UTF-8 bytes as individual
    // code points (latin-1 style); reproduce exactly that string.
    let bytes: &[u8] = b"\xe9\xbd\x90\xe5\xa4\xa9\xe5\xa4\xa7\xe5\x9c\xa3.\
\xe3\x82\xab\xe3\x83\xa9\xe3\x83\x95\xe3\x83\xab\xe3\x81\xaa\xe9\
\x9b\xb2.\
\xec\x82\xac\xeb\x9e\x91\xed\x95\xb4\xec\x9a\x94";
    let digest: String = bytes.iter().map(|&b| b as char).collect();
    let sql = format!("select * from foo where bar = '{digest}'");
    let formatted = fmt(&sql, &reindent());
    let tformatted = format!("select *\nfrom foo\nwhere bar = '{digest}'");
    assert_eq!(formatted, tformatted);
}

#[test]
fn test_issue322_concurrently_is_keyword() {
    let s = "CREATE INDEX CONCURRENTLY myindex ON mytable(col1);";
    let stmts = sqlparse_rs::parse(s).unwrap();
    let p = &stmts[0];
    let toks = p.tokens();
    assert_eq!(toks.len(), 12);
    assert_eq!(toks[0].ttype(), Some(TokenType::KeywordDDL)); // CREATE
    assert_eq!(toks[2].ttype(), Some(TokenType::Keyword)); // INDEX
    assert_eq!(toks[4].ttype(), Some(TokenType::Keyword)); // CONCURRENTLY
    assert_eq!(toks[4].value(), "CONCURRENTLY");
    assert_eq!(toks[6].kind(), Kind::Identifier);
    assert_eq!(toks[6].value(), "myindex");
}

#[test]
fn test_issue359_index_error_assignments() {
    for s in [
        "SELECT @min_price:=MIN(price), @max_price:=MAX(price) FROM shop;",
        "SELECT @min_price:=MIN(price), @max_price:=MAX(price) FROM shop",
    ] {
        sqlparse_rs::parse(s).unwrap_or_else(|e| panic!("case {s:?}: {e}"));
        let o = FormatOptions { strip_comments: true, ..Default::default() };
        sqlparse_rs::format(s, &o).unwrap_or_else(|e| panic!("case {s:?}: {e}"));
    }
}

#[test]
fn test_issue469_copy_as_psql_command() {
    let o = FormatOptions {
        keyword_case: Some(Case::Upper),
        identifier_case: Some(Case::Capitalize),
        ..Default::default()
    };
    assert_eq!(fmt("\\copy select * from foo", &o), "\\copy SELECT * FROM Foo");
}

// Upstream marks this xfail ("Needs to be fixed"), but it passes in Python
// 0.6.1 and here, so it runs.
#[test]
fn test_issue484_comments_and_newlines() {
    let o = FormatOptions { strip_comments: true, ..Default::default() };
    let formatted = fmt(
        &[
            "Create table myTable",
            "(",
            "  myId TINYINT NOT NULL, --my special comment",
            "  myName VARCHAR2(100) NOT NULL",
            ")",
        ]
        .join("\n"),
        &o,
    );
    assert_eq!(
        formatted,
        ["Create table myTable", "(", "  myId TINYINT NOT NULL,", "  myName VARCHAR2(100) NOT NULL", ")"].join("\n")
    );
}

#[test]
fn test_issue485_split_multi() {
    let p_sql = "CREATE OR REPLACE RULE ruled_tab_2rules AS ON INSERT
TO public.ruled_tab
DO instead (
select 1;
select 2;
);";
    assert_eq!(sqlparse_rs::split(p_sql).len(), 1);
}

#[test]
fn test_issue489_tzcasts() {
    let stmts = sqlparse_rs::parse("select bar at time zone 'UTC' as foo").unwrap();
    let last = stmts[0].root().get(-1).unwrap();
    assert!(last.has_alias());
    assert_eq!(last.get_alias().as_deref(), Some("foo"));
}

#[test]
fn test_issue562_tzcasts() {
    // Test that whitespace between 'from' and 'bar' is retained
    let formatted = fmt("SELECT f(HOUR from bar AT TIME ZONE 'UTC') from foo", &reindent());
    assert_eq!(formatted, "SELECT f(HOUR\n         from bar AT TIME ZONE 'UTC')\nfrom foo");
}

#[test]
fn test_as_in_parentheses_indents() {
    // did raise NoneType has no attribute is_group in _process_parentheses
    assert_eq!(fmt("(as foo)", &reindent()), "(as foo)");
}

#[test]
fn test_format_invalid_where_clause() {
    // did raise ValueError
    assert_eq!(fmt("where, foo", &reindent()), "where, foo");
}

#[test]
fn test_splitting_at_and_backticks_issue588() {
    let splitted = sqlparse_rs::split("grant foo to user1@`myhost`; grant bar to user1@`myhost`;");
    assert_eq!(splitted.len(), 2);
    assert_eq!(splitted.last().unwrap(), "grant bar to user1@`myhost`;");
}

#[test]
fn test_comment_between_cte_clauses_issue632() {
    let stmts = sqlparse_rs::parse(
        "
        WITH foo AS (),
             -- A comment before baz subquery
             baz AS ()
        SELECT * FROM baz;",
    )
    .unwrap();
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0].get_type(), "SELECT");
}

#[test]
fn test_copy_issue672() {
    // copy.deepcopy -> Clone
    let stmts = sqlparse_rs::parse("select * from foo").unwrap();
    let p = &stmts[0];
    let copied = p.clone();
    assert_eq!(p.to_string(), copied.to_string());
}

#[test]
fn test_primary_key_issue740() {
    let stmts = sqlparse_rs::parse("PRIMARY KEY").unwrap();
    let p = &stmts[0];
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].ttype(), Some(TokenType::Keyword));
}

#[test]
fn test_alter_table_row_format_issue773() {
    // ROW_FORMAT is a keyword (like ENGINE), so it must not be absorbed into
    // the preceding table name as if it were an alias.
    let stmts = sqlparse_rs::parse("ALTER TABLE mytable ROW_FORMAT=Dynamic").unwrap();
    let p = stmts[0].root();
    let row_format = p.token_next_by_match(TokenType::Keyword, &["ROW_FORMAT"]);
    assert!(row_format.is_some());
    // The table name should be parsed as a standalone identifier.
    let t4 = p.tokens()[4];
    assert_eq!(t4.kind(), Kind::Identifier);
    assert_eq!(t4.get_real_name().as_deref(), Some("mytable"));
    assert_eq!(t4.get_alias(), None);
    // Sanity check: ENGINE (already a keyword) behaves the same way.
    let e = sqlparse_rs::parse("ALTER TABLE mytable ENGINE=InnoDB").unwrap();
    assert_eq!(e[0].tokens()[4].get_real_name().as_deref(), Some("mytable"));
}

#[test]
fn test_materialized_view_issue752() {
    let stmts = sqlparse_rs::parse("CREATE MATERIALIZED VIEW v AS SELECT 1").unwrap();
    assert_eq!(stmts[0].tokens()[2].ttype(), Some(TokenType::Keyword));
    let o = FormatOptions { keyword_case: Some(Case::Upper), ..Default::default() };
    assert_eq!(fmt("create materialized view v as select 1", &o), "CREATE MATERIALIZED VIEW v AS SELECT 1");
}

#[test]
fn test_between_leading_dot_float_issue601() {
    // A keyword followed by a float literal written without a leading zero
    // (e.g. ``.03``) must not be reclassified as an identifier because of the
    // following period.
    for sql in ["a BETWEEN .03 AND .06", "a between .03 and .06"] {
        let stmts = sqlparse_rs::parse(sql).unwrap();
        let p = stmts[0].root();
        assert!(p.token_next_by_match(TokenType::Keyword, &["BETWEEN"]).is_some(), "case {sql:?}");
        let floats: Vec<&str> =
            p.flatten().filter(|t| t.ttype() == Some(TokenType::NumberFloat)).map(|t| t.value()).collect();
        assert_eq!(floats, [".03", ".06"], "case {sql:?}");
        // 'and' must remain a keyword too, not be absorbed into an identifier.
        assert!(p.token_next_by_match(TokenType::Keyword, &["AND"]).is_some(), "case {sql:?}");
    }
}

#[test]
fn test_keyword_before_qualified_name_still_grouped() {
    // Regression guard for issue #601 fix: member access such as
    // ``schema.name`` (with or without surrounding spaces) must keep working.
    for stmt in ["select foo.bar", "select foo . bar", "select a.b.c"] {
        let stmts = sqlparse_rs::parse(stmt).unwrap();
        assert!(stmts[0].root().token_next_by_kind(&[Kind::Identifier]).is_some(), "case {stmt:?}");
    }
}

#[test]
fn test_max_recursion() {
    // Python lowers sys.setrecursionlimit(100), parses 1,000 nested brackets
    // and expects SQLParseError. With default limits the grouping-depth
    // guard fires first, in Python as here.
    let sql = format!("{}{}", "[".repeat(1000), "]".repeat(1000));
    assert_eq!(sqlparse_rs::parse(&sql).unwrap_err(), SqlParseError::MaxDepth(100));
    // With that guard off, Python hits its interpreter recursion limit and
    // reports "Maximum recursion depth exceeded". The port has a fixed
    // ceiling that gives the same message.
    let mut lexer = sqlparse_rs::Lexer::new();
    lexer.set_limits(sqlparse_rs::grouping::Limits { max_depth: None, max_tokens: None });
    let err = sqlparse_rs::parse_with(&lexer, &sql).unwrap_err();
    assert_eq!(err, SqlParseError::Recursion);
    assert_eq!(err.to_string(), "Maximum recursion depth exceeded");
}

#[test]
fn test_format_malformed_input_does_not_crash() {
    // Upstream only checks that these don't raise. Compare the output too.
    let cases: [(&str, FormatOptions, &str); 5] = [
        ("( as )", FormatOptions { reindent: true, ..Default::default() }, "(as)"),
        ("( as )", FormatOptions { strip_whitespace: true, ..Default::default() }, "(as)"),
        ("( :: )", FormatOptions { reindent: true, ..Default::default() }, "(::)"),
        ("case , end", FormatOptions { reindent_aligned: true, ..Default::default() }, "case ,\n             end"),
        (
            "case when a then begin b end else c end",
            FormatOptions { reindent_aligned: true, ..Default::default() },
            "case when a then begin b end else c end",
        ),
    ];
    for (sql, opts, expected) in cases {
        assert_eq!(sqlparse_rs::format(sql, &opts).as_deref(), Ok(expected), "case {sql:?} {opts:?}");
    }
}
