//! Port of python-sqlparse `tests/test_grouping.py`.

use sqlparse::{Kind, Statement, TokenType};

fn parse1(s: &str) -> Statement {
    sqlparse::parse(s).unwrap().into_iter().next().unwrap()
}

#[test]
fn test_grouping_parenthesis() {
    let s = "select (select (x3) x2) and (y2) bar";
    let st = parse1(s);
    let parsed = st.root();
    assert_eq!(parsed.to_string(), s);
    assert_eq!(parsed.tokens().len(), 7);
    assert_eq!(parsed.tokens()[2].kind(), Kind::Parenthesis);
    assert_eq!(parsed.get(-1).unwrap().kind(), Kind::Identifier);
    assert_eq!(parsed.tokens()[2].tokens().len(), 5);
    assert_eq!(parsed.tokens()[2].tokens()[3].kind(), Kind::Identifier);
    assert_eq!(parsed.tokens()[2].tokens()[3].tokens()[0].kind(), Kind::Parenthesis);
    assert_eq!(parsed.tokens()[2].tokens()[3].tokens().len(), 3);
}

#[test]
fn test_grouping_assignment() {
    for s in ["foo := 1;", "foo := 1"] {
        let st = parse1(s);
        let parsed = st.root();
        assert_eq!(parsed.tokens().len(), 1, "case {s:?}");
        assert_eq!(parsed.tokens()[0].kind(), Kind::Assignment, "case {s:?}");
    }
}

#[test]
fn test_grouping_typed_literal() {
    for s in ["x > DATE '2020-01-01'", "x > TIMESTAMP '2020-01-01 00:00:00'"] {
        let st = parse1(s);
        let parsed = st.root();
        assert_eq!(parsed.tokens()[0].tokens()[4].kind(), Kind::TypedLiteral, "case {s:?}");
    }
}

#[test]
fn test_compare_expr() {
    // `None` stands for Python's `sql.Token`, of which every node is an instance.
    let cases: &[(&str, Option<Kind>, Option<Kind>)] = &[
        ("select a from b where c < d + e", Some(Kind::Identifier), Some(Kind::Identifier)),
        ("select a from b where c < d + interval '1 day'", Some(Kind::Identifier), Some(Kind::TypedLiteral)),
        ("select a from b where c < d + interval '6' month", Some(Kind::Identifier), Some(Kind::TypedLiteral)),
        ("select a from b where c < current_timestamp - interval '1 day'", None, Some(Kind::TypedLiteral)),
    ];
    for &(s, a, b) in cases {
        let st = parse1(s);
        let parsed = st.root();
        assert_eq!(parsed.to_string(), s, "case {s:?}");
        assert_eq!(parsed.tokens()[2].kind(), Kind::Identifier, "case {s:?}");
        assert_eq!(parsed.tokens()[6].kind(), Kind::Identifier, "case {s:?}");
        assert_eq!(parsed.tokens()[8].kind(), Kind::Where, "case {s:?}");
        assert_eq!(parsed.tokens().len(), 9, "case {s:?}");
        let where_ = parsed.tokens()[8];
        assert_eq!(where_.tokens()[2].kind(), Kind::Comparison, "case {s:?}");
        assert_eq!(where_.tokens().len(), 3, "case {s:?}");
        let comparison = where_.tokens()[2];
        assert_eq!(comparison.tokens()[0].kind(), Kind::Identifier, "case {s:?}");
        assert_eq!(comparison.tokens()[2].ttype(), Some(TokenType::OperatorComparison), "case {s:?}");
        assert_eq!(comparison.tokens()[4].kind(), Kind::Operation, "case {s:?}");
        assert_eq!(comparison.tokens().len(), 5, "case {s:?}");
        let operation = comparison.tokens()[4];
        if let Some(a) = a {
            assert!(operation.tokens()[0].is_instance(a), "case {s:?}");
        }
        assert_eq!(operation.tokens()[2].ttype(), Some(TokenType::Operator), "case {s:?}");
        if let Some(b) = b {
            assert!(operation.tokens()[4].is_instance(b), "case {s:?}");
        }
        assert_eq!(operation.tokens().len(), 5, "case {s:?}");
    }
}

#[test]
fn test_grouping_identifiers() {
    let s = r#"select foo.bar from "myscheme"."table" where fail. order"#;
    let st = parse1(s);
    let parsed = st.root();
    assert_eq!(parsed.to_string(), s);
    assert_eq!(parsed.tokens()[2].kind(), Kind::Identifier);
    assert_eq!(parsed.tokens()[6].kind(), Kind::Identifier);
    assert_eq!(parsed.tokens()[8].kind(), Kind::Where);

    let s = "select * from foo where foo.id = 1";
    let st = parse1(s);
    let parsed = st.root();
    assert_eq!(parsed.to_string(), s);
    assert_eq!(parsed.get(-1).unwrap().get(-1).unwrap().tokens()[0].kind(), Kind::Identifier);

    let s = r#"select * from (select "foo"."id" from foo)"#;
    let st = parse1(s);
    let parsed = st.root();
    assert_eq!(parsed.to_string(), s);
    assert_eq!(parsed.get(-1).unwrap().tokens()[3].kind(), Kind::Identifier);

    for s in [
        "INSERT INTO `test` VALUES('foo', 'bar');",
        "INSERT INTO `test` VALUES(1, 2), (3, 4), (5, 6);",
        "INSERT INTO `test(a, b)` VALUES(1, 2), (3, 4), (5, 6);",
    ] {
        let st = parse1(s);
        let parsed = st.root();
        let types: Vec<Option<TokenType>> =
            parsed.tokens().iter().filter(|l| !l.is_whitespace()).map(|l| l.ttype()).collect();
        assert_eq!(
            types,
            vec![Some(TokenType::KeywordDML), Some(TokenType::Keyword), None, None, Some(TokenType::Punctuation)],
            "case {s:?}"
        );
        assert_eq!(parsed.tokens()[6].kind(), Kind::Values, "case {s:?}");
    }

    let s = "select 1.0*(a+b) as col, sum(c)/sum(d) from myschema.mytable";
    let st = parse1(s);
    let parsed = st.root();
    assert_eq!(parsed.tokens().len(), 7);
    assert_eq!(parsed.tokens()[2].kind(), Kind::IdentifierList);
    assert_eq!(parsed.tokens()[2].tokens().len(), 4);
    let identifiers = parsed.tokens()[2].get_identifiers();
    assert_eq!(identifiers.len(), 2);
    assert_eq!(identifiers[0].get_alias().as_deref(), Some("col"));
}

#[test]
fn test_simple_identifiers() {
    for s in [
        "1 as f",
        "foo as f",
        "foo f",
        "1/2 as f",
        "1/2 f",
        "1<2 as f", // issue327
        "1<2 f",
    ] {
        let st = parse1(s);
        assert_eq!(st.root().tokens()[0].kind(), Kind::Identifier, "case {s:?}");
    }
}

#[test]
fn test_group_identifier_list() {
    for s in [
        "foo, bar",
        "sum(a), sum(b)",
        "sum(a) as x, b as y",
        "sum(a)::integer, b",
        "sum(a)/count(b) as x, y",
        "sum(a)::integer as x, y",
        "sum(a)::integer/count(b) as x, y", // issue297
    ] {
        let st = parse1(s);
        assert_eq!(st.root().tokens()[0].kind(), Kind::IdentifierList, "case {s:?}");
    }
}

#[test]
fn test_grouping_identifier_wildcard() {
    let st = parse1("a.*, b.id");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::IdentifierList);
    assert_eq!(p.tokens()[0].tokens()[0].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].get(-1).unwrap().kind(), Kind::Identifier);
}

#[test]
fn test_grouping_identifier_name_wildcard() {
    let st = parse1("a.*");
    let t = st.root().tokens()[0];
    assert_eq!(t.get_name().as_deref(), Some("*"));
    assert!(t.is_wildcard());
}

#[test]
fn test_grouping_identifier_invalid() {
    let st = parse1("a.");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Identifier);
    assert!(!p.tokens()[0].has_alias());
    assert_eq!(p.tokens()[0].get_name(), None);
    assert_eq!(p.tokens()[0].get_real_name(), None);
    assert_eq!(p.tokens()[0].get_parent_name().as_deref(), Some("a"));
}

#[test]
fn test_grouping_identifier_invalid_in_middle() {
    // issue261
    let s = "SELECT foo. FROM foo";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.tokens()[2].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[2].tokens()[1].ttype(), Some(TokenType::Punctuation));
    assert_eq!(p.tokens()[3].ttype(), Some(TokenType::Whitespace));
    assert_eq!(p.tokens()[2].to_string(), "foo.");
}

#[test]
fn test_grouping_identifer_as() {
    // issue507
    for s in ["foo as (select *)", "foo as(select *)"] {
        let st = parse1(s);
        let p = st.root();
        assert_eq!(p.tokens()[0].kind(), Kind::Identifier, "case {s:?}");
        let token = p.tokens()[0].tokens()[2];
        assert_eq!(token.ttype(), Some(TokenType::Keyword), "case {s:?}");
        assert_eq!(token.normalized(), "AS", "case {s:?}");
    }
}

#[test]
fn test_grouping_identifier_as_invalid() {
    // issue8
    let st = parse1("foo as select *");
    let p = st.root();
    // Python: `assert len(p.tokens), 5` (always true as written)
    assert!(!p.tokens().is_empty());
    assert_eq!(p.tokens()[0].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens().len(), 1);
    assert_eq!(p.tokens()[2].ttype(), Some(TokenType::Keyword));
}

#[test]
fn test_grouping_identifier_function() {
    let st = parse1("foo() as bar");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens()[0].kind(), Kind::Function);

    let st = parse1("foo()||col2 bar");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens()[0].kind(), Kind::Operation);
    assert_eq!(p.tokens()[0].tokens()[0].tokens()[0].kind(), Kind::Function);

    let st = parse1("foo(c1) over win1 as bar");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens()[0].kind(), Kind::Function);
    assert_eq!(p.tokens()[0].tokens()[0].tokens().len(), 4);
    assert_eq!(p.tokens()[0].tokens()[0].tokens()[3].kind(), Kind::Over);
    assert_eq!(p.tokens()[0].tokens()[0].tokens()[3].tokens()[2].kind(), Kind::Identifier);

    let st = parse1("foo(c1) over (partition by c2 order by c3) as bar");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens()[0].kind(), Kind::Function);
    assert_eq!(p.tokens()[0].tokens()[0].tokens().len(), 4);
    assert_eq!(p.tokens()[0].tokens()[0].tokens()[3].kind(), Kind::Over);
    assert_eq!(p.tokens()[0].tokens()[0].tokens()[3].tokens()[2].kind(), Kind::Parenthesis);
}

#[test]
fn test_grouping_operation() {
    for s in ["foo+100", "foo + 100", "foo*100"] {
        let st = parse1(s);
        assert_eq!(st.root().tokens()[0].kind(), Kind::Operation, "case {s:?}");
    }
}

#[test]
fn test_grouping_identifier_list() {
    let st = parse1("a, b, c");
    assert_eq!(st.root().tokens()[0].kind(), Kind::IdentifierList);
    let st = parse1("(a, b, c)");
    assert_eq!(st.root().tokens()[0].tokens()[1].kind(), Kind::IdentifierList);
}

#[test]
fn test_grouping_identifier_list_subquery() {
    // identifier lists should still work in subqueries with aliases
    let st = parse1("select * from (select a, b + c as d from table) sub");
    let p = st.root();
    let subquery = p.get(-1).unwrap().tokens()[0];
    let found = subquery.token_next_by_kind(&[Kind::IdentifierList]);
    assert!(found.is_some());
    let (idx, _iden_list) = found.unwrap();
    // all the identifiers should be within the IdentifierList
    // Python: `subquery.token_next_by(i=sql.Identifier, idx=idx)` searches from
    // idx + 1; the Rust API has no start index, so scan the children manually.
    let ilist = subquery.tokens().into_iter().skip(idx + 1).find(|t| t.is_instance(Kind::Identifier));
    assert!(ilist.is_none());
}

#[test]
fn test_grouping_identifier_list_case() {
    let st = parse1("a, case when 1 then 2 else 3 end as b, c");
    assert_eq!(st.root().tokens()[0].kind(), Kind::IdentifierList);
    let st = parse1("(a, case when 1 then 2 else 3 end as b, c)");
    assert_eq!(st.root().tokens()[0].tokens()[1].kind(), Kind::IdentifierList);
}

#[test]
fn test_grouping_identifier_list_other() {
    // issue2
    let st = parse1("select *, null, 1, 'foo', bar from mytable, x");
    let p = st.root();
    assert_eq!(p.tokens()[2].kind(), Kind::IdentifierList);
    assert_eq!(p.tokens()[2].tokens().len(), 13);
}

#[test]
fn test_grouping_identifier_list_with_inline_comments() {
    // issue163
    let st = parse1("foo /* a comment */, bar");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::IdentifierList);
    assert_eq!(p.tokens()[0].tokens()[0].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens()[3].kind(), Kind::Identifier);
}

#[test]
fn test_grouping_identifiers_with_operators() {
    let st = parse1("a+b as c from table where (d-e)%2= 1");
    assert_eq!(st.flatten().filter(|x| x.ttype() == Some(TokenType::Name)).count(), 5);
}

#[test]
fn test_grouping_identifier_list_with_order() {
    // issue101
    let st = parse1("1, 2 desc, 3");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::IdentifierList);
    assert_eq!(p.tokens()[0].tokens()[3].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens()[3].to_string(), "2 desc");
}

#[test]
fn test_grouping_nested_identifier_with_order() {
    // issue745
    let st = parse1("(a desc)");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Parenthesis);
    assert_eq!(p.tokens()[0].tokens()[1].kind(), Kind::Identifier);
    assert_eq!(p.tokens()[0].tokens()[1].to_string(), "a desc");
}

#[test]
fn test_grouping_where() {
    let s = "select * from foo where bar = 1 order by id desc";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.to_string(), s);
    assert_eq!(p.tokens().len(), 12);

    let s = "select x from (select y from foo where bar = 1) z";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.to_string(), s);
    assert_eq!(p.get(-1).unwrap().tokens()[0].get(-2).unwrap().kind(), Kind::Where);
}

#[test]
fn test_grouping_where_union() {
    for s in ["select 1 where 1 = 2 union select 2", "select 1 where 1 = 2 union all select 2"] {
        let st = parse1(s);
        assert!(st.root().tokens()[5].value().starts_with("union"), "case {s:?}");
    }
}

#[test]
fn test_returning_kw_ends_where_clause() {
    let s = "delete from foo where x > y returning z";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.tokens()[6].kind(), Kind::Where);
    assert_eq!(p.tokens()[7].ttype(), Some(TokenType::Keyword));
    assert_eq!(p.tokens()[7].value(), "returning");
}

#[test]
fn test_into_kw_ends_where_clause() {
    // issue324
    let s = "select * from foo where a = 1 into baz";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.tokens()[8].kind(), Kind::Where);
    assert_eq!(p.tokens()[9].ttype(), Some(TokenType::Keyword));
    assert_eq!(p.tokens()[9].value(), "into");
}

#[test]
fn test_grouping_typecast() {
    // note: typecast needs to be 2nd token for this test
    for (sql, expected) in [
        ("select foo::integer from bar", "integer"),
        (
            "select (current_database())::information_schema.sql_identifier",
            "information_schema.sql_identifier",
        ),
    ] {
        let st = parse1(sql);
        assert_eq!(st.root().tokens()[2].get_typecast().as_deref(), Some(expected), "case {sql:?}");
    }
}

#[test]
fn test_grouping_alias() {
    let s = "select foo as bar from mytable";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.to_string(), s);
    assert_eq!(p.tokens()[2].get_real_name().as_deref(), Some("foo"));
    assert_eq!(p.tokens()[2].get_alias().as_deref(), Some("bar"));

    let s = "select foo from mytable t1";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.to_string(), s);
    assert_eq!(p.tokens()[6].get_real_name().as_deref(), Some("mytable"));
    assert_eq!(p.tokens()[6].get_alias().as_deref(), Some("t1"));

    let s = "select foo::integer as bar from mytable";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.to_string(), s);
    assert_eq!(p.tokens()[2].get_alias().as_deref(), Some("bar"));

    let s = "SELECT DISTINCT (current_database())::information_schema.sql_identifier AS view";
    let st = parse1(s);
    let p = st.root();
    assert_eq!(p.to_string(), s);
    assert_eq!(p.tokens()[4].get_alias().as_deref(), Some("view"));
}

#[test]
fn test_grouping_alias_case() {
    // see issue46
    let st = parse1("CASE WHEN 1 THEN 2 ELSE 3 END foo");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].get_alias().as_deref(), Some("foo"));
}

#[test]
fn test_grouping_alias_ctas() {
    let st = parse1("CREATE TABLE tbl1 AS SELECT coalesce(t1.col1, 0) AS col1 FROM t1");
    let p = st.root();
    assert_eq!(p.tokens()[10].get_alias().as_deref(), Some("col1"));
    assert_eq!(p.tokens()[10].tokens()[0].kind(), Kind::Function);
}

#[test]
fn test_grouping_alias_ctas_lowercase_as() {
    // 'as' is case-insensitive; a lowercase keyword in CREATE TABLE ... AS
    // SELECT must not disable function grouping in the SELECT body.
    let st = parse1("create table tbl1 as select coalesce(t1.col1, 0) as col1 from t1");
    let p = st.root();
    assert_eq!(p.tokens()[10].get_alias().as_deref(), Some("col1"));
    assert_eq!(p.tokens()[10].tokens()[0].kind(), Kind::Function);
}

#[test]
fn test_grouping_subquery_no_parens() {
    // When a THEN clause contains a subquery w/o parenthesis around it *and*
    // a WHERE condition, the WHERE grouper consumes END too.
    // This takes makes sure that it doesn't fail.
    let st = parse1("CASE WHEN 1 THEN select 2 where foo = 1 end");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Case);
}

#[test]
fn test_grouping_alias_returns_none() {
    // see issue185 and issue445
    for s in ["foo.bar", "x, y", "x > y", "x / y"] {
        let st = parse1(s);
        let p = st.root();
        assert_eq!(p.tokens().len(), 1, "case {s:?}");
        assert_eq!(p.tokens()[0].get_alias(), None, "case {s:?}");
    }
}

#[test]
fn test_grouping_idlist_function() {
    // see issue10 too
    let st = parse1("foo(1) x, bar");
    assert_eq!(st.root().tokens()[0].kind(), Kind::IdentifierList);
}

#[test]
fn test_grouping_comparison_exclude() {
    // make sure operators are not handled too lazy
    let st = parse1("(=)");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Parenthesis);
    assert_ne!(p.tokens()[0].tokens()[1].kind(), Kind::Comparison);
    let st = parse1("(a=1)");
    assert_eq!(st.root().tokens()[0].tokens()[1].kind(), Kind::Comparison);
    let st = parse1("(a>=1)");
    assert_eq!(st.root().tokens()[0].tokens()[1].kind(), Kind::Comparison);
}

#[test]
fn test_grouping_function() {
    let st = parse1("foo()");
    assert_eq!(st.root().tokens()[0].kind(), Kind::Function);

    let st = parse1("foo(null, bar)");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Function);
    assert_eq!(p.tokens()[0].get_parameters().len(), 2);

    let st = parse1("foo(5) over win1");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Function);
    assert_eq!(p.tokens()[0].get_parameters().len(), 1);
    assert_eq!(p.tokens()[0].get_window().map(|w| w.kind()), Some(Kind::Identifier));

    let st = parse1("foo(5) over (PARTITION BY c1)");
    let p = st.root();
    assert_eq!(p.tokens()[0].kind(), Kind::Function);
    assert_eq!(p.tokens()[0].get_parameters().len(), 1);
    assert_eq!(p.tokens()[0].get_window().map(|w| w.kind()), Some(Kind::Parenthesis));
}

#[test]
fn test_grouping_function_not_in() {
    // issue183
    let st = parse1("in(1, 2)");
    let p = st.root();
    assert_eq!(p.tokens().len(), 2);
    assert_eq!(p.tokens()[0].ttype(), Some(TokenType::Keyword));
    assert_eq!(p.tokens()[1].kind(), Kind::Parenthesis);
}

#[test]
fn test_grouping_varchar() {
    let st = parse1(r#""text" Varchar(50) NOT NULL"#);
    assert_eq!(st.root().tokens()[2].kind(), Kind::Function);
}

#[test]
fn test_statement_get_type() {
    let f = |sql: &str| parse1(sql).get_type();
    assert_eq!(f("select * from foo"), "SELECT");
    assert_eq!(f("update foo"), "UPDATE");
    assert_eq!(f(" update foo"), "UPDATE");
    assert_eq!(f("\nupdate foo"), "UPDATE");
    assert_eq!(f("foo"), "UNKNOWN");
}

#[test]
fn test_identifier_with_operators() {
    // issue 53
    let st = parse1("foo||bar");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Operation);
    // again with whitespaces
    let st = parse1("foo || bar");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Operation);
}

#[test]
fn test_identifier_with_op_trailing_ws() {
    // make sure trailing whitespace isn't grouped with identifier
    let st = parse1("foo || bar ");
    let p = st.root();
    assert_eq!(p.tokens().len(), 2);
    assert_eq!(p.tokens()[0].kind(), Kind::Operation);
    assert_eq!(p.tokens()[1].ttype(), Some(TokenType::Whitespace));
}

#[test]
fn test_identifier_with_string_literals() {
    let st = parse1("foo + 'bar'");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Operation);
}

// test_identifier_string_concat is commented out upstream as well.

#[test]
fn test_identifier_consumes_ordering() {
    // issue89
    let st = parse1("select * from foo order by c1 desc, c2, c3");
    let p = st.root();
    let last = p.get(-1).unwrap();
    assert_eq!(last.kind(), Kind::IdentifierList);
    let ids = last.get_identifiers();
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[0].get_name().as_deref(), Some("c1"));
    assert_eq!(ids[0].get_ordering().as_deref(), Some("DESC"));
    assert_eq!(ids[1].get_name().as_deref(), Some("c2"));
    assert_eq!(ids[1].get_ordering(), None);
}

#[test]
fn test_comparison_with_keywords() {
    // issue90
    // in fact these are assignments, but for now we don't distinguish them
    let st = parse1("foo = NULL");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Comparison);
    assert_eq!(p.tokens()[0].tokens().len(), 5);
    assert_eq!(p.tokens()[0].left().unwrap().value(), "foo");
    assert_eq!(p.tokens()[0].right().unwrap().value(), "NULL");
    // make sure it's case-insensitive
    let st = parse1("foo = null");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Comparison);
}

#[test]
fn test_comparison_with_floats() {
    // issue145
    let st = parse1("foo = 25.5");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Comparison);
    assert_eq!(p.tokens()[0].tokens().len(), 5);
    assert_eq!(p.tokens()[0].left().unwrap().value(), "foo");
    assert_eq!(p.tokens()[0].right().unwrap().value(), "25.5");
}

#[test]
fn test_comparison_with_parenthesis() {
    // issue23
    let st = parse1("(3 + 4) = 7");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Comparison);
    let comp = p.tokens()[0];
    assert_eq!(comp.left().unwrap().kind(), Kind::Parenthesis);
    assert_eq!(comp.right().unwrap().ttype(), Some(TokenType::NumberInteger));
}

#[test]
fn test_comparison_with_strings() {
    // issue148
    for operator in [
        "=", "!=", ">", "<", "<=", ">=", "~", "~~", "!~~", "LIKE", "NOT LIKE", "ILIKE", "NOT ILIKE",
    ] {
        let st = parse1(&format!("foo {operator} 'bar'"));
        let p = st.root();
        assert_eq!(p.tokens().len(), 1, "case {operator:?}");
        assert_eq!(p.tokens()[0].kind(), Kind::Comparison, "case {operator:?}");
        assert_eq!(p.tokens()[0].right().unwrap().value(), "'bar'", "case {operator:?}");
        assert_eq!(p.tokens()[0].right().unwrap().ttype(), Some(TokenType::StringSingle), "case {operator:?}");
    }
}

#[test]
fn test_like_and_ilike_comparison() {
    enum Exp {
        // (ttype, regex or None)
        T(TokenType, Option<&'static str>),
        // group kind + regex on its value
        K(Kind, &'static str),
    }
    fn validate_where_clause(where_clause: sqlparse::Node<'_>, expected_tokens: &[Exp]) {
        assert_eq!(where_clause.tokens().len(), expected_tokens.len());
        for (where_token, expected) in where_clause.tokens().into_iter().zip(expected_tokens) {
            if where_token.ttype().is_some() {
                match expected {
                    Exp::T(tt, Some(v)) => assert!(where_token.match_regex(*tt, &[v])),
                    // values=None: Python only checks the ttype
                    Exp::T(tt, None) => assert!(where_token.match_(*tt, &[])),
                    Exp::K(..) => panic!("expected a group, got {where_token:?}"),
                }
            } else {
                // Certain tokens, such as comparison tokens, do not define a ttype that can be
                // matched against. For these tokens, we ensure that the token instance is of
                // the expected type and has a value conforming to specified regular expression
                match expected {
                    Exp::K(k, re) => {
                        // Python re.match: anchored at the start only.
                        let re = regex::Regex::new(&format!("^(?:{re})")).unwrap();
                        assert!(where_token.is_instance(*k) && re.is_match(where_token.value()));
                    }
                    Exp::T(..) => panic!("expected a leaf, got {where_token:?}"),
                }
            }
        }
    }

    let stmts = sqlparse::parse("select * from mytable where mytable.mycolumn LIKE 'expr%' limit 5;").unwrap();
    assert_eq!(stmts.len(), 1);
    let wheres: Vec<_> = stmts[0].tokens().into_iter().filter(|t| t.is_instance(Kind::Where)).collect();
    assert_eq!(wheres.len(), 1);
    validate_where_clause(
        wheres[0],
        &[
            Exp::T(TokenType::Keyword, Some("where")),
            Exp::T(TokenType::Whitespace, None),
            Exp::K(Kind::Comparison, r"mytable.mycolumn LIKE.*"),
            Exp::T(TokenType::Whitespace, None),
        ],
    );

    let stmts =
        sqlparse::parse("select * from mytable where mycolumn NOT ILIKE '-expr' group by othercolumn;").unwrap();
    assert_eq!(stmts.len(), 1);
    let wheres: Vec<_> = stmts[0].tokens().into_iter().filter(|t| t.is_instance(Kind::Where)).collect();
    assert_eq!(wheres.len(), 1);
    validate_where_clause(
        wheres[0],
        &[
            Exp::T(TokenType::Keyword, Some("where")),
            Exp::T(TokenType::Whitespace, None),
            Exp::K(Kind::Comparison, r"mycolumn NOT ILIKE.*"),
            Exp::T(TokenType::Whitespace, None),
        ],
    );
}

#[test]
fn test_comparison_with_functions() {
    // issue230
    let st = parse1("foo = DATE(bar.baz)");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Comparison);
    assert_eq!(p.tokens()[0].tokens().len(), 5);
    assert_eq!(p.tokens()[0].left().unwrap().value(), "foo");
    assert_eq!(p.tokens()[0].right().unwrap().value(), "DATE(bar.baz)");

    let st = parse1("DATE(foo.bar) = DATE(bar.baz)");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Comparison);
    assert_eq!(p.tokens()[0].tokens().len(), 5);
    assert_eq!(p.tokens()[0].left().unwrap().value(), "DATE(foo.bar)");
    assert_eq!(p.tokens()[0].right().unwrap().value(), "DATE(bar.baz)");

    let st = parse1("DATE(foo.bar) = bar.baz");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Comparison);
    assert_eq!(p.tokens()[0].tokens().len(), 5);
    assert_eq!(p.tokens()[0].left().unwrap().value(), "DATE(foo.bar)");
    assert_eq!(p.tokens()[0].right().unwrap().value(), "bar.baz");
}

#[test]
fn test_comparison_with_typed_literal() {
    let st = parse1("foo = DATE 'bar.baz'");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    let comp = p.tokens()[0];
    assert_eq!(comp.kind(), Kind::Comparison);
    assert_eq!(comp.tokens().len(), 5);
    assert_eq!(comp.left().unwrap().value(), "foo");
    assert_eq!(comp.right().unwrap().kind(), Kind::TypedLiteral);
    assert_eq!(comp.right().unwrap().value(), "DATE 'bar.baz'");
}

#[test]
fn test_forloops() {
    for start in ["FOR", "FOREACH"] {
        let st = parse1(&format!("{start} foo in bar LOOP foobar END LOOP"));
        let p = st.root();
        assert_eq!(p.tokens().len(), 1, "case {start:?}");
        assert_eq!(p.tokens()[0].kind(), Kind::For, "case {start:?}");
    }
}

#[test]
fn test_nested_for() {
    let st = parse1("FOR foo LOOP FOR bar LOOP END LOOP END LOOP");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    let for1 = p.tokens()[0];
    assert_eq!(for1.tokens()[0].value(), "FOR");
    assert_eq!(for1.get(-1).unwrap().value(), "END LOOP");
    let for2 = for1.tokens()[6];
    assert_eq!(for2.kind(), Kind::For);
    assert_eq!(for2.tokens()[0].value(), "FOR");
    assert_eq!(for2.get(-1).unwrap().value(), "END LOOP");
}

#[test]
fn test_begin() {
    let st = parse1("BEGIN foo END");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    assert_eq!(p.tokens()[0].kind(), Kind::Begin);
}

#[test]
fn test_keyword_followed_by_parenthesis() {
    let st = parse1("USING(somecol");
    let p = st.root();
    assert_eq!(p.tokens().len(), 3);
    assert_eq!(p.tokens()[0].ttype(), Some(TokenType::Keyword));
    assert_eq!(p.tokens()[1].ttype(), Some(TokenType::Punctuation));
}

#[test]
fn test_nested_begin() {
    let st = parse1("BEGIN foo BEGIN bar END END");
    let p = st.root();
    assert_eq!(p.tokens().len(), 1);
    let outer = p.tokens()[0];
    assert_eq!(outer.tokens()[0].value(), "BEGIN");
    assert_eq!(outer.get(-1).unwrap().value(), "END");
    let inner = outer.tokens()[4];
    assert_eq!(inner.tokens()[0].value(), "BEGIN");
    assert_eq!(inner.get(-1).unwrap().value(), "END");
    assert_eq!(inner.kind(), Kind::Begin);
}

#[test]
fn test_aliased_column_without_as() {
    let st = parse1("foo bar");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].get_real_name().as_deref(), Some("foo"));
    assert_eq!(p[0].get_alias().as_deref(), Some("bar"));

    let st = parse1("foo.bar baz");
    let p = st.tokens()[0];
    assert_eq!(p.get_parent_name().as_deref(), Some("foo"));
    assert_eq!(p.get_real_name().as_deref(), Some("bar"));
    assert_eq!(p.get_alias().as_deref(), Some("baz"));
}

#[test]
fn test_qualified_function() {
    let st = parse1("foo()");
    let p = st.tokens()[0];
    assert_eq!(p.get_parent_name(), None);
    assert_eq!(p.get_real_name().as_deref(), Some("foo"));

    let st = parse1("foo.bar()");
    let p = st.tokens()[0];
    assert_eq!(p.get_parent_name().as_deref(), Some("foo"));
    assert_eq!(p.get_real_name().as_deref(), Some("bar"));
}

#[test]
fn test_aliased_function_without_as() {
    let st = parse1("foo() bar");
    let p = st.tokens()[0];
    assert_eq!(p.get_parent_name(), None);
    assert_eq!(p.get_real_name().as_deref(), Some("foo"));
    assert_eq!(p.get_alias().as_deref(), Some("bar"));

    let st = parse1("foo.bar() baz");
    let p = st.tokens()[0];
    assert_eq!(p.get_parent_name().as_deref(), Some("foo"));
    assert_eq!(p.get_real_name().as_deref(), Some("bar"));
    assert_eq!(p.get_alias().as_deref(), Some("baz"));
}

#[test]
fn test_aliased_literal_without_as() {
    let st = parse1("1 foo");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].get_alias().as_deref(), Some("foo"));
}

#[test]
fn test_grouping_as_cte() {
    let st = parse1("foo AS WITH apple AS 1, banana AS 2");
    let p = st.tokens();
    assert!(p.len() > 4);
    assert_eq!(p[0].get_alias(), None);
    assert_eq!(p[2].value(), "AS");
    assert_eq!(p[4].value(), "WITH");
}

#[test]
fn test_grouping_create_table() {
    let st = parse1("create table db.tbl (a string)");
    let p = st.tokens();
    assert_eq!(p[4].value(), "db.tbl");
}
