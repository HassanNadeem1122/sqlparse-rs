//! Port of upstream tests/test_format.py.
//!
//! Python tests that pass an invalid *value* for an option are only ported
//! when that value can be expressed in the typed `FormatOptions`; the rest
//! are marked "Not ported" below (13 cases in total).

use sqlparse::{format, Case, FormatOptions, OutputLanguage, SqlParseError};

fn fmt(sql: &str, o: &FormatOptions) -> String {
    format(sql, o).unwrap_or_else(|e| panic!("format({sql:?}) failed: {e:?}"))
}

fn reindent(sql: &str) -> String {
    fmt(sql, &FormatOptions { reindent: true, ..Default::default() })
}

fn strip_comments(sql: &str) -> String {
    fmt(sql, &FormatOptions { strip_comments: true, ..Default::default() })
}

fn strip_ws(sql: &str) -> String {
    fmt(sql, &FormatOptions { strip_whitespace: true, ..Default::default() })
}

fn kw(c: Case) -> FormatOptions {
    FormatOptions { keyword_case: Some(c), ..Default::default() }
}

fn ident(c: Case) -> FormatOptions {
    FormatOptions { identifier_case: Some(c), ..Default::default() }
}

// ---------------------------------------------------------------- TestFormat

#[test]
fn format_test_keywordcase() {
    let sql = "select * from bar; -- select foo\n";
    assert_eq!(fmt(sql, &kw(Case::Upper)), "SELECT * FROM bar; -- select foo\n");
    assert_eq!(fmt(sql, &kw(Case::Capitalize)), "Select * From bar; -- select foo\n");
    assert_eq!(fmt(&sql.to_uppercase(), &kw(Case::Lower)), "select * from BAR; -- SELECT FOO\n");
}

#[test]
fn format_test_keywordcase_invalid_option() {
    // Not ported: invalid value is unrepresentable in typed FormatOptions (keyword_case)
    // Closest analogue: the string parser rejects the value.
    assert_eq!(Case::parse("foo"), None);
}

#[test]
fn format_test_identifiercase() {
    let sql = "select * from bar; -- select foo\n";
    assert_eq!(fmt(sql, &ident(Case::Upper)), "select * from BAR; -- select foo\n");
    assert_eq!(fmt(sql, &ident(Case::Capitalize)), "select * from Bar; -- select foo\n");
    assert_eq!(fmt(&sql.to_uppercase(), &ident(Case::Lower)), "SELECT * FROM bar; -- SELECT FOO\n");
}

// test_identifiercase_invalid_option:
// Not ported: invalid value is unrepresentable in typed FormatOptions (identifier_case)

#[test]
fn format_test_identifiercase_quotes() {
    let sql = r#"select * from "foo"."bar""#;
    assert_eq!(fmt(sql, &ident(Case::Upper)), r#"select * from "foo"."bar""#);
}

#[test]
fn format_test_strip_comments_single() {
    let cases: &[(&str, &str)] = &[
        ("select *-- statement starts here\nfrom foo", "select *\nfrom foo"),
        ("select * -- statement starts here\nfrom foo", "select *\nfrom foo"),
        ("select-- foo\nfrom -- bar\nwhere", "select\nfrom\nwhere"),
        ("select *-- statement starts here\n\nfrom foo", "select *\n\nfrom foo"),
        ("select * from foo-- statement starts here\nwhere", "select * from foo\nwhere"),
        ("select a-- statement starts here\nfrom foo", "select a\nfrom foo"),
        (
            concat!("--comment\nselect a-- statement starts here\n", "from foo--comment\nf"),
            "select a\nfrom foo\nf",
        ),
        ("--A;--B;", ""),
        ("--A;\n--B;", ""),
    ];
    for (sql, expected) in cases {
        assert_eq!(strip_comments(sql), *expected, "input: {sql:?}");
    }
}

// test_strip_comments_invalid_option:
// Not ported: invalid value is unrepresentable in typed FormatOptions (strip_comments=None)

#[test]
fn format_test_strip_comments_multi() {
    let sc = FormatOptions { strip_comments: true, ..Default::default() };
    let scw = FormatOptions { strip_comments: true, strip_whitespace: true, ..Default::default() };
    let cases: &[(&str, &FormatOptions, &str)] = &[
        ("/* sql starts here */\nselect", &sc, "select"),
        // note whitespace is preserved, see issue 772
        ("/* sql starts here */ select", &sc, " select"),
        ("/*\n * sql starts here\n */\nselect", &sc, "select"),
        ("/* sql starts here */", &sc, ""),
        ("/* sql starts here */\n/* or here */", &scw, ""),
        ("select (/* sql starts here */ select 2)", &scw, "select (select 2)"),
        ("select (/* sql /* starts here */ select 2)", &scw, "select (select 2)"),
    ];
    for (sql, o, expected) in cases {
        assert_eq!(fmt(sql, o), *expected, "input: {sql:?}");
    }
}

#[test]
fn format_test_strip_comments_preserves_linebreak() {
    let cases: &[(&str, &str)] = &[
        ("select * -- a comment\r\nfrom foo", "select *\nfrom foo"),
        ("select * -- a comment\nfrom foo", "select *\nfrom foo"),
        ("select * -- a comment\rfrom foo", "select *\nfrom foo"),
        ("select * -- a comment\r\n\r\nfrom foo", "select *\n\nfrom foo"),
        ("select * -- a comment\n\nfrom foo", "select *\n\nfrom foo"),
    ];
    for (sql, expected) in cases {
        assert_eq!(strip_comments(sql), *expected, "input: {sql:?}");
    }
}

#[test]
fn format_test_strip_comments_preserves_whitespace() {
    // see issue772
    assert_eq!(strip_comments("SELECT 1/*bar*/ AS foo"), "SELECT 1 AS foo");
}

#[test]
fn format_test_strip_comments_preserves_hint() {
    let cases: &[(&str, &str)] = &[
        ("select --+full(u)", "select --+full(u)"),
        ("#+ hint\nselect * from foo", "#+ hint\nselect * from foo"),
        ("select --+full(u)\n--comment simple", "select --+full(u)\n"),
        ("#+ hint\nselect * from foo\n# comment simple", "#+ hint\nselect * from foo\n"),
        (
            "SELECT /*+cluster(T)*/* FROM T_EEE T where A >:1",
            "SELECT /*+cluster(T)*/* FROM T_EEE T where A >:1",
        ),
        (
            "insert /*+ DIRECT */ into sch.table_name as select * from foo",
            "insert /*+ DIRECT */ into sch.table_name as select * from foo",
        ),
    ];
    for (sql, expected) in cases {
        assert_eq!(strip_comments(sql), *expected, "input: {sql:?}");
    }
}

#[test]
fn format_test_strip_ws() {
    assert_eq!(strip_ws("select\n* from      foo\n\twhere  ( 1 = 2 )\n"), "select * from foo where (1 = 2)");
    assert_eq!(strip_ws("select -- foo\nfrom    bar\n"), "select -- foo\nfrom bar");
}

// test_strip_ws_invalid_option:
// Not ported: invalid value is unrepresentable in typed FormatOptions (strip_whitespace=None)

#[test]
fn format_test_preserve_ws() {
    // preserve at least one whitespace after subgroups
    assert_eq!(strip_ws("select\n* /* foo */  from bar "), "select * /* foo */ from bar");
}

#[test]
fn format_test_notransform_of_quoted_crlf() {
    // Make sure that CR/CR+LF characters inside string literals don't get
    // affected by the formatter.
    let s1 = "SELECT some_column LIKE 'value\r'";
    let s2 = "SELECT some_column LIKE 'value\r'\r\nWHERE id = 1\n";
    let s3 = "SELECT some_column LIKE 'value\\'\r' WHERE id = 1\r";
    let s4 = "SELECT some_column LIKE 'value\\\\\\'\r' WHERE id = 1\r\n";
    let f = |s: &str| fmt(s, &FormatOptions::default());
    assert_eq!(f(s1), "SELECT some_column LIKE 'value\r'");
    assert_eq!(f(s2), "SELECT some_column LIKE 'value\r'\nWHERE id = 1\n");
    assert_eq!(f(s3), "SELECT some_column LIKE 'value\\'\r' WHERE id = 1\n");
    assert_eq!(f(s4), "SELECT some_column LIKE 'value\\\\\\'\r' WHERE id = 1\n");
}

// ------------------------------------------------- TestFormatReindentAligned

fn aligned(sql: &str) -> String {
    fmt(sql, &FormatOptions { reindent_aligned: true, ..Default::default() })
}

#[test]
fn format_reindent_aligned_test_basic() {
    let sql = "
            select a, b as bb,c from table
            join (select a * 2 as a from new_table) other
            on table.a = other.a
            where c is true
            and b between 3 and 4
            or d is 'blue'
            limit 10
            ";
    assert_eq!(
        aligned(sql),
        [
            "select a,",
            "       b as bb,",
            "       c",
            "  from table",
            "  join (",
            "        select a * 2 as a",
            "          from new_table",
            "       ) other",
            "    on table.a = other.a",
            " where c is true",
            "   and b between 3 and 4",
            "    or d is 'blue'",
            " limit 10",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_aligned_test_joins() {
    let sql = "
            select * from a
            join b on a.one = b.one
            left join c on c.two = a.two and c.three = a.three
            full outer join d on d.three = a.three
            cross join e on e.four = a.four
            join f using (one, two, three)
            ";
    assert_eq!(
        aligned(sql),
        [
            "select *",
            "  from a",
            "  join b",
            "    on a.one = b.one",
            "  left join c",
            "    on c.two = a.two",
            "   and c.three = a.three",
            "  full outer join d",
            "    on d.three = a.three",
            " cross join e",
            "    on e.four = a.four",
            "  join f using (one, two, three)",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_aligned_test_case_statement() {
    let sql = "
            select a,
            case when a = 0
            then 1
            when bb = 1 then 1
            when c = 2 then 2
            else 0 end as d,
            extra_col
            from table
            where c is true
            and b between 3 and 4
            ";
    assert_eq!(
        aligned(sql),
        [
            "select a,",
            "       case when a = 0  then 1",
            "            when bb = 1 then 1",
            "            when c = 2  then 2",
            "            else 0",
            "             end as d,",
            "       extra_col",
            "  from table",
            " where c is true",
            "   and b between 3 and 4",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_aligned_test_case_statement_with_between() {
    let sql = "
            select a,
            case when a = 0
            then 1
            when bb = 1 then 1
            when c = 2 then 2
            when d between 3 and 5 then 3
            else 0 end as d,
            extra_col
            from table
            where c is true
            and b between 3 and 4
            ";
    assert_eq!(
        aligned(sql),
        [
            "select a,",
            "       case when a = 0             then 1",
            "            when bb = 1            then 1",
            "            when c = 2             then 2",
            "            when d between 3 and 5 then 3",
            "            else 0",
            "             end as d,",
            "       extra_col",
            "  from table",
            " where c is true",
            "   and b between 3 and 4",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_aligned_test_group_by() {
    let sql = "
            select a, b, c, sum(x) as sum_x, count(y) as cnt_y
            from table
            group by a,b,c
            having sum(x) > 1
            and count(y) > 5
            order by 3,2,1
            ";
    assert_eq!(
        aligned(sql),
        [
            "select a,",
            "       b,",
            "       c,",
            "       sum(x) as sum_x,",
            "       count(y) as cnt_y",
            "  from table",
            " group by a,",
            "          b,",
            "          c",
            "having sum(x) > 1",
            "   and count(y) > 5",
            " order by 3,",
            "          2,",
            "          1",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_aligned_test_group_by_subquery() {
    // TODO: add subquery alias when test_identifier_list_subquery fixed
    let sql = "
            select *, sum_b + 2 as mod_sum
            from (
              select a, sum(b) as sum_b
              from table
              group by a,z)
            order by 1,2
            ";
    assert_eq!(
        aligned(sql),
        [
            "select *,",
            "       sum_b + 2 as mod_sum",
            "  from (",
            "        select a,",
            "               sum(b) as sum_b",
            "          from table",
            "         group by a,",
            "                  z",
            "       )",
            " order by 1,",
            "          2",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_aligned_test_window_functions() {
    let sql = "
            select a,
            SUM(a) OVER (PARTITION BY b ORDER BY c ROWS
            BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) as sum_a,
            ROW_NUMBER() OVER
            (PARTITION BY b, c ORDER BY d DESC) as row_num
            from table";
    assert_eq!(
        aligned(sql),
        [
            "select a,",
            concat!(
                "       SUM(a) OVER (PARTITION BY b ORDER BY c ROWS ",
                "BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) as sum_a,"
            ),
            concat!("       ROW_NUMBER() OVER ", "(PARTITION BY b, c ORDER BY d DESC) as row_num"),
            "  from table",
        ]
        .join("\n")
    );
}

// ------------------------------------------------- TestSpacesAroundOperators

fn spaces(sql: &str) -> String {
    fmt(sql, &FormatOptions { use_space_around_operators: true, ..Default::default() })
}

#[test]
fn spaces_around_operators_test_basic() {
    let sql = concat!("select a+b as d from table ", "where (c-d)%2= 1 and e> 3.0/4 and z^2 <100");
    assert_eq!(
        spaces(sql),
        concat!("select a + b as d from table ", "where (c - d) % 2 = 1 and e > 3.0 / 4 and z ^ 2 < 100")
    );
}

#[test]
fn spaces_around_operators_test_bools() {
    assert_eq!(spaces("select * from table where a &&b or c||d"), "select * from table where a && b or c || d");
}

#[test]
fn spaces_around_operators_test_nested() {
    assert_eq!(
        spaces("select *, case when a-b then c end from table"),
        "select *, case when a - b then c end from table"
    );
}

#[test]
fn spaces_around_operators_test_wildcard_vs_mult() {
    assert_eq!(spaces("select a*b-c from table"), "select a * b - c from table");
}

// -------------------------------------------------------- TestFormatReindent

#[test]
fn format_reindent_test_option() {
    // Not ported: invalid value is unrepresentable in typed FormatOptions (reindent=2)
    // Not ported: invalid value is unrepresentable in typed FormatOptions (indent_tabs=2)
    // Not ported: invalid value is unrepresentable in typed FormatOptions (indent_width='foo')
    // indent_width=-12: negative is unrepresentable; Some(0) is the closest invalid value.
    let r = format("foo", &FormatOptions { reindent: true, indent_width: Some(0), ..Default::default() });
    assert!(matches!(r, Err(SqlParseError::InvalidOption(_))), "indent_width=0: {r:?}");
    // Not ported: invalid value is unrepresentable in typed FormatOptions (wrap_after='foo')
    // Not ported: invalid value is unrepresentable in typed FormatOptions (wrap_after=-12)
    // Not ported: invalid value is unrepresentable in typed FormatOptions (comma_first='foo')
}

#[test]
fn format_reindent_test_stmts() {
    assert_eq!(reindent("select foo; select bar"), "select foo;\n\nselect bar");
    assert_eq!(reindent("select foo"), "select foo");
    assert_eq!(reindent("select foo; -- test\n select bar"), "select foo; -- test\n\nselect bar");
}

#[test]
fn format_reindent_test_keywords() {
    assert_eq!(
        reindent("select * from foo union select * from bar;"),
        ["select *", "from foo", "union", "select *", "from bar;"].join("\n")
    );
}

#[test]
fn format_reindent_test_keywords_between() {
    // issue 14: don't break AND after BETWEEN
    assert_eq!(
        reindent("and foo between 1 and 2 and bar = 3"),
        ["", "and foo between 1 and 2", "and bar = 3"].join("\n")
    );
}

#[test]
fn format_reindent_test_parenthesis() {
    assert_eq!(
        reindent("select count(*) from (select * from foo);"),
        ["select count(*)", "from", "  (select *", "   from foo);"].join("\n")
    );
    for s in [
        "select f(1)",
        "select f( 1 )",
        "select f(\n\n\n1\n\n\n)",
        "select f(\n\n\n 1 \n\n\n)",
        "select f(\n\n\n  1  \n\n\n)",
    ] {
        assert_eq!(reindent(s), "select f(1)", "input: {s:?}");
    }
}

#[test]
fn format_reindent_test_where() {
    assert_eq!(
        reindent("select * from foo where bar = 1 and baz = 2 or bzz = 3;"),
        ["select *", "from foo", "where bar = 1", "  and baz = 2", "  or bzz = 3;"].join("\n")
    );
    assert_eq!(
        reindent("select * from foo where bar = 1 and (baz = 2 or bzz = 3);"),
        ["select *", "from foo", "where bar = 1", "  and (baz = 2", "       or bzz = 3);"].join("\n")
    );
}

#[test]
fn format_reindent_test_join() {
    let cases: &[(&str, &str)] = &[
        ("select * from foo join bar on 1 = 2", "join bar on 1 = 2"),
        ("select * from foo inner join bar on 1 = 2", "inner join bar on 1 = 2"),
        ("select * from foo left outer join bar on 1 = 2", "left outer join bar on 1 = 2"),
        ("select * from foo straight_join bar on 1 = 2", "straight_join bar on 1 = 2"),
    ];
    for (s, last) in cases {
        assert_eq!(reindent(s), ["select *", "from foo", last].join("\n"), "input: {s:?}");
    }
}

#[test]
fn format_reindent_test_identifier_list() {
    assert_eq!(
        reindent("select foo, bar, baz from table1, table2 where 1 = 2"),
        ["select foo,", "       bar,", "       baz", "from table1,", "     table2", "where 1 = 2"].join("\n")
    );
    assert_eq!(
        reindent("select a.*, b.id from a, b"),
        ["select a.*,", "       b.id", "from a,", "     b"].join("\n")
    );
}

#[test]
fn format_reindent_test_identifier_list_with_wrap_after() {
    let o = FormatOptions { reindent: true, wrap_after: 14, ..Default::default() };
    assert_eq!(
        fmt("select foo, bar, baz from table1, table2 where 1 = 2", &o),
        ["select foo, bar,", "       baz", "from table1, table2", "where 1 = 2"].join("\n")
    );
}

#[test]
fn format_reindent_test_identifier_list_comment_first() {
    let o = FormatOptions { reindent: true, comma_first: true, ..Default::default() };
    // not the 3: It cleans up whitespace too!
    assert_eq!(
        fmt("select foo, bar, baz from table where foo in (1, 2,3)", &o),
        [
            "select foo",
            "     , bar",
            "     , baz",
            "from table",
            "where foo in (1",
            "            , 2",
            "            , 3)",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_test_identifier_list_with_functions() {
    let s = concat!("select 'abc' as foo, coalesce(col1, col2)||col3 as bar,", "col3 from my_table");
    assert_eq!(
        reindent(s),
        [
            "select 'abc' as foo,",
            "       coalesce(col1, col2)||col3 as bar,",
            "       col3",
            "from my_table",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_test_long_identifier_list_with_functions() {
    let o = FormatOptions { reindent: true, wrap_after: 30, ..Default::default() };
    let s = concat!(
        "select 'abc' as foo, json_build_object('a',  a,",
        "'b', b, 'c', c, 'd', d, 'e', e) as col2",
        "col3 from my_table"
    );
    assert_eq!(
        fmt(s, &o),
        [
            "select 'abc' as foo,",
            "       json_build_object('a',",
            "         a, 'b', b, 'c', c, 'd', d,",
            "         'e', e) as col2col3",
            "from my_table",
        ]
        .join("\n")
    );
}

#[test]
fn format_reindent_test_case() {
    assert_eq!(
        reindent("case when foo = 1 then 2 when foo = 3 then 4 else 5 end"),
        ["case", "    when foo = 1 then 2", "    when foo = 3 then 4", "    else 5", "end"].join("\n")
    );
}

#[test]
fn format_reindent_test_case2() {
    assert_eq!(
        reindent("case(foo) when bar = 1 then 2 else 3 end"),
        ["case(foo)", "    when bar = 1 then 2", "    else 3", "end"].join("\n")
    );
}

#[test]
fn format_reindent_test_nested_identifier_list() {
    // issue4
    assert_eq!(
        reindent("(foo as bar, bar1, bar2 as bar3, b4 as b5)"),
        ["(foo as bar,", " bar1,", " bar2 as bar3,", " b4 as b5)"].join("\n")
    );
}

#[test]
fn format_reindent_test_duplicate_linebreaks() {
    // issue3
    assert_eq!(reindent("select c1 -- column1\nfrom foo"), ["select c1 -- column1", "from foo"].join("\n"));
    let r = fmt(
        "select c1 -- column1\nfrom foo",
        &FormatOptions { reindent: true, strip_comments: true, ..Default::default() },
    );
    assert_eq!(r, ["select c1", "from foo"].join("\n"));
    assert_eq!(
        reindent("select c1\nfrom foo\norder by c1"),
        ["select c1", "from foo", "order by c1"].join("\n")
    );
    assert_eq!(
        reindent("select c1 from t1 where (c1 = 1) order by c1"),
        ["select c1", "from t1", "where (c1 = 1)", "order by c1"].join("\n")
    );
}

#[test]
fn format_reindent_test_keywordfunctions() {
    // issue36
    assert_eq!(
        reindent("select max(a) b, foo, bar"),
        ["select max(a) b,", "       foo,", "       bar"].join("\n")
    );
}

#[test]
fn format_reindent_test_identifier_and_functions() {
    // issue45
    assert_eq!(
        reindent("select foo.bar, nvl(1) from dual"),
        ["select foo.bar,", "       nvl(1)", "from dual"].join("\n")
    );
}

#[test]
fn format_reindent_test_insert_values() {
    // issue 329
    assert_eq!(reindent("insert into foo values (1, 2)"), ["insert into foo", "values (1, 2)"].join("\n"));
    assert_eq!(
        reindent("insert into foo values (1, 2), (3, 4), (5, 6)"),
        ["insert into foo", "values (1, 2),", "       (3, 4),", "       (5, 6)"].join("\n")
    );
    assert_eq!(
        reindent("insert into foo(a, b) values (1, 2), (3, 4), (5, 6)"),
        ["insert into foo(a, b)", "values (1, 2),", "       (3, 4),", "       (5, 6)"].join("\n")
    );

    let cf = FormatOptions { reindent: true, comma_first: true, ..Default::default() };
    assert_eq!(fmt("insert into foo values (1, 2)", &cf), ["insert into foo", "values (1, 2)"].join("\n"));
    assert_eq!(
        fmt("insert into foo values (1, 2), (3, 4), (5, 6)", &cf),
        ["insert into foo", "values (1, 2)", "     , (3, 4)", "     , (5, 6)"].join("\n")
    );
    assert_eq!(
        fmt("insert into foo(a, b) values (1, 2), (3, 4), (5, 6)", &cf),
        ["insert into foo(a, b)", "values (1, 2)", "     , (3, 4)", "     , (5, 6)"].join("\n")
    );
}

// ---------------------------------------------------------- TestOutputFormat

fn out(lang: OutputLanguage) -> FormatOptions {
    FormatOptions { output_format: Some(lang), ..Default::default() }
}

fn out_reindent(lang: OutputLanguage) -> FormatOptions {
    FormatOptions { output_format: Some(lang), reindent: true, ..Default::default() }
}

#[test]
fn output_format_test_python() {
    let sql = "select * from foo;";
    assert_eq!(fmt(sql, &out(OutputLanguage::Python)), "sql = 'select * from foo;'");
    assert_eq!(
        fmt(sql, &out_reindent(OutputLanguage::Python)),
        ["sql = ('select * '", "       'from foo;')"].join("\n")
    );
}

#[test]
fn output_format_test_python_multiple_statements() {
    let sql = "select * from foo; select 1 from dual";
    assert_eq!(
        fmt(sql, &out(OutputLanguage::Python)),
        ["sql = 'select * from foo; '", "sql2 = 'select 1 from dual'"].join("\n")
    );
}

#[test]
#[ignore = "xfail upstream: Needs fixing"]
fn output_format_test_python_multiple_statements_with_formatting() {
    let sql = "select * from foo; select 1 from dual";
    assert_eq!(
        fmt(sql, &out_reindent(OutputLanguage::Python)),
        ["sql = ('select * '", "       'from foo;')", "sql2 = ('select 1 '", "        'from dual')"].join("\n")
    );
}

#[test]
fn output_format_test_php() {
    let sql = "select * from foo;";
    assert_eq!(fmt(sql, &out(OutputLanguage::Php)), "$sql = \"select * from foo;\";");
    assert_eq!(
        fmt(sql, &out_reindent(OutputLanguage::Php)),
        ["$sql  = \"select * \";", "$sql .= \"from foo;\";"].join("\n")
    );
}

#[test]
fn output_format_test_python_escapes_backslashes() {
    // GHSA-3496-9g83-7v6x
    let sql = "select '\\foo\\'";
    assert_eq!(fmt(sql, &out(OutputLanguage::Python)), "sql = 'select \\'\\\\foo\\\\\\''");
}

#[test]
fn output_format_test_php_escapes_backslashes() {
    // GHSA-3496-9g83-7v6x
    let sql = "select '\\foo\\'";
    assert_eq!(fmt(sql, &out(OutputLanguage::Php)), "$sql = \"select \'\\\\foo\\\\\'\";");
}

#[test]
fn output_format_test_php_escapes_dollar_signs() {
    // CVE-2026-112307
    let cases: &[(&str, &str)] = &[
        // plain variable interpolation
        ("SELECT '$name'", r#"$sql = "SELECT '\$name'";"#),
        // expression interpolation payloads
        ("SELECT '${expr}'", r#"$sql = "SELECT '\${expr}'";"#),
        ("SELECT '{${expr}}'", r#"$sql = "SELECT '{\${expr}}'";"#),
        ("SELECT '{$obj->prop}'", r#"$sql = "SELECT '{\$obj->prop}'";"#),
        // PostgreSQL dollar-quoted strings
        ("SELECT $body$text$body$", r#"$sql = "SELECT \$body\$text\$body\$";"#),
        // quoted identifiers and comments
        ("SELECT \"$table\"", r#"$sql = "SELECT \"\$table\"";"#),
        ("SELECT 1 /* $name */", r#"$sql = "SELECT 1 /* \$name */";"#),
        // an existing backslash must not neutralize the dollar escape
        ("SELECT '\\$name'", r#"$sql = "SELECT '\\\$name'";"#),
    ];
    for (sql, expected) in cases {
        assert_eq!(fmt(sql, &out(OutputLanguage::Php)), *expected, "input: {sql:?}");
    }
}

#[test]
fn output_format_test_php_dollar_escape_multiline() {
    let sql = "select $a$x$a$\nfrom foo where b = '$c'";
    assert_eq!(
        fmt(sql, &out(OutputLanguage::Php)),
        ["$sql  = \"select \\$a\\$x\\$a\\$ \";", "$sql .= \"from foo where b = '\\$c'\";"].join("\n")
    );
}

#[test]
fn output_format_test_php_variable_name_keeps_dollar() {
    // only SQL content is escaped, not the generated assignment target
    assert_eq!(
        fmt("select 1; select 2", &out(OutputLanguage::Php)),
        "$sql = \"select 1; \";\n$sql2 = \"select 2\";"
    );
}

#[test]
fn output_format_test_python_dollar_signs_unchanged() {
    // "$" has no special meaning in single-quoted Python strings
    let sql = "select '$name' from $t$x$t$";
    assert_eq!(fmt(sql, &out(OutputLanguage::Python)), "sql = 'select \\'$name\\' from $t$x$t$'");
}

#[test]
fn output_format_test_sql() {
    // "sql" is an allowed option but has no effect; in Rust it is `output_format: None`.
    let sql = "select * from foo;";
    assert_eq!(fmt(sql, &FormatOptions { output_format: None, ..Default::default() }), "select * from foo;");
}

// test_invalid_option (TestOutputFormat):
// Not ported: invalid value is unrepresentable in typed FormatOptions (output_format='foo')

// ----------------------------------------------------------- free functions

#[test]
fn test_format_column_ordering() {
    // issue89
    assert_eq!(
        reindent("select * from foo order by c1 desc, c2, c3;"),
        ["select *", "from foo", "order by c1 desc,", "         c2,", "         c3;"].join("\n")
    );
}

#[test]
fn test_truncate_strings() {
    let sql = format!("update foo set value = '{}';", "x".repeat(1000));
    let formatted = fmt(&sql, &FormatOptions { truncate_strings: Some(10), ..Default::default() });
    assert_eq!(formatted, "update foo set value = 'xxxxxxxxxx[...]';");
    let formatted = fmt(
        &sql,
        &FormatOptions { truncate_strings: Some(3), truncate_char: Some("YYY".into()), ..Default::default() },
    );
    assert_eq!(formatted, "update foo set value = 'xxxYYY';");
}

#[test]
fn test_truncate_strings_invalid_option2() {
    // Not ported: invalid value is unrepresentable in typed FormatOptions (truncate_strings='bar')
    // -1 is unrepresentable as usize; Some(1) is the closest invalid value.
    for (label, n) in [("-1 (as 1)", 1usize), ("0", 0)] {
        let r = format("foo", &FormatOptions { truncate_strings: Some(n), ..Default::default() });
        assert!(matches!(r, Err(SqlParseError::InvalidOption(_))), "truncate_strings={label}: {r:?}");
    }
}

#[test]
fn test_truncate_strings_doesnt_truncate_identifiers() {
    for sql in ["select verrrylongcolumn from foo", r#"select "verrrylongcolumn" from "foo""#] {
        assert_eq!(fmt(sql, &FormatOptions { truncate_strings: Some(2), ..Default::default() }), sql, "input: {sql:?}");
    }
}

#[test]
fn test_having_produces_newline() {
    let sql = concat!("select * from foo, bar where bar.id = foo.bar_id ", "having sum(bar.value) > 100");
    assert_eq!(
        reindent(sql),
        ["select *", "from foo,", "     bar", "where bar.id = foo.bar_id", "having sum(bar.value) > 100"].join("\n")
    );
}

#[test]
fn test_format_right_margin_invalid_option() {
    // Not ported: invalid value is unrepresentable in typed FormatOptions (right_margin='ten')
    let r = format("foo", &FormatOptions { right_margin: Some(2), ..Default::default() });
    assert!(matches!(r, Err(SqlParseError::InvalidOption(_))), "right_margin=2: {r:?}");
}

#[test]
#[ignore = "xfail upstream: Needs fixing (right_margin raises NotImplementedError)"]
fn test_format_right_margin() {
    // TODO: Needs better test, only raises exception right now
    format("foo", &FormatOptions { right_margin: Some(79), ..Default::default() }).unwrap();
}

/// Companion to the xfail above: documents the current behaviour that makes
/// it fail in both Python (NotImplementedError) and Rust.
#[test]
fn test_format_right_margin_not_implemented() {
    let r = format("foo", &FormatOptions { right_margin: Some(79), ..Default::default() });
    assert!(matches!(r, Err(SqlParseError::NotImplemented(_))), "{r:?}");
}

#[test]
fn test_format_json_ops() {
    // issue542
    assert_eq!(reindent("select foo->'bar', foo->'bar';"), "select foo->'bar',\n       foo->'bar';");
}

#[test]
fn test_compact() {
    // issue783
    let cases: &[(&str, &str, &str)] = &[(
        "case when foo then 1 else bar end",
        "case\n    when foo then 1\n    else bar\nend",
        "case when foo then 1 else bar end",
    )];
    for (sql, expected_normal, expected_compact) in cases {
        assert_eq!(reindent(sql), *expected_normal, "normal, input: {sql:?}");
        let compact = fmt(sql, &FormatOptions { reindent: true, compact: true, ..Default::default() });
        assert_eq!(compact, *expected_compact, "compact, input: {sql:?}");
    }
}

#[test]
fn test_strip_ws_removes_trailing_ws_in_groups() {
    // issue782
    assert_eq!(strip_ws("( where foo = bar  ) from"), "(where foo = bar) from");
}
