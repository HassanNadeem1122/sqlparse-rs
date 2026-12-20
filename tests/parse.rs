//! Port of python-sqlparse `tests/test_parse.py`.

use sqlparse::lexer::{Builtin, Rule};
use sqlparse::{keywords, Kind, Lexer, Statement, TokenType};

fn parse1(s: &str) -> Statement {
    sqlparse::parse(s).unwrap().into_iter().next().unwrap()
}

/// `[(t.ttype, t.value) for t in stmt if t.ttype not in T.Whitespace]`
fn non_ws(st: &Statement) -> Vec<(Option<TokenType>, String)> {
    st.tokens()
        .into_iter()
        .filter(|t| !t.ttype().is_some_and(|x| x.is_a(TokenType::Whitespace)))
        .map(|t| (t.ttype(), t.value().to_string()))
        .collect()
}

#[test]
fn test_parse_tokenize() {
    let s = "select * from foo;";
    let stmts = sqlparse::parse(s).unwrap();
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0].to_string(), s);
}

#[test]
fn test_parse_multistatement() {
    let sql1 = "select * from foo;";
    let sql2 = "select * from bar;";
    let stmts = sqlparse::parse(&format!("{sql1}{sql2}")).unwrap();
    assert_eq!(stmts.len(), 2);
    assert_eq!(stmts[0].to_string(), sql1);
    assert_eq!(stmts[1].to_string(), sql2);
}

#[test]
fn test_parse_newlines() {
    for s in ["select\n*from foo;", "select\r\n*from foo", "select\r*from foo", "select\r\n*from foo\n"] {
        assert_eq!(parse1(s).to_string(), s, "case {s:?}");
    }
}

#[test]
fn test_parse_within() {
    let s = "foo(col1, col2)";
    let st = parse1(s);
    let p = st.root();
    let col1 = p.tokens()[0].tokens()[1].tokens()[1].tokens()[0];
    assert!(col1.within(Kind::Function));
}

#[test]
fn test_parse_child_of() {
    let st = parse1("(col1, col2)");
    let p = st.root();
    assert!(p.tokens()[0].tokens()[1].is_child_of(p.tokens()[0]));
    let st = parse1("select foo");
    let p = st.root();
    assert!(!p.tokens()[2].is_child_of(p.tokens()[0]));
    assert!(p.tokens()[2].is_child_of(p));
}

#[test]
fn test_parse_has_ancestor() {
    let st = parse1("foo or (bar, baz)");
    let p = st.root();
    let last = p.get(-1).unwrap();
    let baz = last.tokens()[1].get(-1).unwrap();
    assert!(baz.has_ancestor(last.tokens()[1]));
    assert!(baz.has_ancestor(last));
    assert!(baz.has_ancestor(p));
}

#[test]
fn test_parse_float() {
    for s in [".5", ".51", "1.5", "12.5"] {
        let st = parse1(s);
        let t = st.tokens();
        assert_eq!(t.len(), 1, "case {s:?}");
        assert_eq!(t[0].ttype(), Some(TokenType::NumberFloat), "case {s:?}");
    }
}

#[test]
fn test_parse_placeholder() {
    for (s, holder) in [
        ("select * from foo where user = ?", "?"),
        ("select * from foo where user = :1", ":1"),
        ("select * from foo where user = :name", ":name"),
        ("select * from foo where user = %s", "%s"),
        ("select * from foo where user = $a", "$a"),
    ] {
        let st = parse1(s);
        let t = st.root().get(-1).unwrap().tokens();
        let last = t.last().unwrap();
        assert_eq!(last.ttype(), Some(TokenType::NamePlaceholder), "case {s:?}");
        assert_eq!(last.value(), holder, "case {s:?}");
    }
}

#[test]
fn test_parse_modulo_not_placeholder() {
    let tokens = sqlparse::tokenize("x %3");
    assert_eq!(tokens[2].0, TokenType::Operator);
}

#[test]
fn test_parse_access_symbol() {
    // see issue27
    let st = parse1("select a.[foo bar] as foo");
    let t = st.root().get(-1).unwrap();
    assert_eq!(t.kind(), Kind::Identifier);
    assert_eq!(t.get_name().as_deref(), Some("foo"));
    assert_eq!(t.get_real_name().as_deref(), Some("[foo bar]"));
    assert_eq!(t.get_parent_name().as_deref(), Some("a"));
}

#[test]
fn test_parse_square_brackets_notation_isnt_too_greedy() {
    // see issue153
    let st = parse1("[foo], [bar]");
    let t = st.tokens();
    assert_eq!(t[0].kind(), Kind::IdentifierList);
    assert_eq!(t[0].tokens().len(), 4);
    assert_eq!(t[0].tokens()[0].get_real_name().as_deref(), Some("[foo]"));
    assert_eq!(t[0].get(-1).unwrap().get_real_name().as_deref(), Some("[bar]"));
}

#[test]
fn test_parse_square_brackets_notation_isnt_too_greedy2() {
    // see issue583
    let st = parse1("[(foo[i])]");
    assert_eq!(st.tokens()[0].kind(), Kind::SquareBrackets); // not Identifier!
}

#[test]
fn test_parse_keyword_like_identifier() {
    // see issue47
    let st = parse1("foo.key");
    let t = st.tokens();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].kind(), Kind::Identifier);
}

#[test]
fn test_parse_function_parameter() {
    // see issue94
    let st = parse1("abs(some_col)");
    let t = st.tokens()[0].get_parameters();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].kind(), Kind::Identifier);
}

#[test]
fn test_parse_function_param_single_literal() {
    let st = parse1("foo(5)");
    let t = st.tokens()[0].get_parameters();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].ttype(), Some(TokenType::NumberInteger));
}

#[test]
fn test_parse_nested_function() {
    let st = parse1("foo(bar(5))");
    let t = st.tokens()[0].get_parameters();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].kind(), Kind::Function);
}

#[test]
fn test_parse_casted_params() {
    let st = parse1("foo(DATE '2023-11-14', TIMESTAMP '2023-11-15')");
    let t = st.tokens()[0].get_parameters();
    assert_eq!(t.len(), 2);
}

#[test]
fn test_parse_div_operator() {
    let st = parse1("col1 DIV 5 AS div_col1");
    let p = st.tokens();
    assert_eq!(p[0].tokens()[0].tokens()[2].ttype(), Some(TokenType::Operator));
    assert_eq!(p[0].get_alias().as_deref(), Some("div_col1"));
}

#[test]
fn test_quoted_identifier() {
    let st = parse1(r#"select x.y as "z" from foo"#);
    let t = st.tokens();
    assert_eq!(t[2].kind(), Kind::Identifier);
    assert_eq!(t[2].get_name().as_deref(), Some("z"));
    assert_eq!(t[2].get_real_name().as_deref(), Some("y"));
}

#[test]
fn test_valid_identifier_names() {
    for name in [
        "foo", "_foo",   // issue175
        "1_data",        // valid MySQL table name, see issue337
        "業者名稱",      // valid at least for SQLite3, see issue641
    ] {
        let st = parse1(name);
        let t = st.tokens();
        assert_eq!(t[0].kind(), Kind::Identifier, "case {name:?}");
        assert_eq!(t[0].get_name().as_deref(), Some(name), "case {name:?}");
    }
}

#[test]
fn test_psql_quotation_marks() {
    // issue83

    // regression: make sure plain $$ work
    let t = sqlparse::split(
        "
    CREATE OR REPLACE FUNCTION testfunc1(integer) RETURNS integer AS $$
          ....
    $$ LANGUAGE plpgsql;
    CREATE OR REPLACE FUNCTION testfunc2(integer) RETURNS integer AS $$
          ....
    $$ LANGUAGE plpgsql;",
    );
    assert_eq!(t.len(), 2);

    // make sure $SOMETHING$ works too
    let t = sqlparse::split(
        "
    CREATE OR REPLACE FUNCTION testfunc1(integer) RETURNS integer AS $PROC_1$
          ....
    $PROC_1$ LANGUAGE plpgsql;
    CREATE OR REPLACE FUNCTION testfunc2(integer) RETURNS integer AS $PROC_2$
          ....
    $PROC_2$ LANGUAGE plpgsql;",
    );
    assert_eq!(t.len(), 2);

    // operators are valid infront of dollar quoted strings
    let t = sqlparse::split("UPDATE SET foo =$$bar;SELECT bar$$");
    assert_eq!(t.len(), 1);

    // identifiers must be separated by whitespace
    let t = sqlparse::split("UPDATE SET foo TO$$bar;SELECT bar$$");
    assert_eq!(t.len(), 2);
}

#[test]
fn test_double_precision_is_builtin() {
    let st = parse1("DOUBLE PRECISION");
    let t = st.tokens();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].ttype(), Some(TokenType::NameBuiltin));
    assert_eq!(t[0].value(), "DOUBLE PRECISION");
}

#[test]
fn test_placeholder() {
    for ph in ["?", ":1", ":foo", "%s", "%(foo)s"] {
        let st = parse1(ph);
        let p = st.tokens();
        assert_eq!(p.len(), 1, "case {ph:?}");
        assert_eq!(p[0].ttype(), Some(TokenType::NamePlaceholder), "case {ph:?}");
    }
}

#[test]
fn test_scientific_numbers() {
    for (num, expected) in [
        ("6.67428E-8", Some(TokenType::NumberFloat)),
        ("1.988e33", Some(TokenType::NumberFloat)),
        ("1e-12", Some(TokenType::NumberFloat)),
        ("e1", None),
    ] {
        let st = parse1(num);
        let p = st.tokens();
        assert_eq!(p.len(), 1, "case {num:?}");
        assert_eq!(p[0].ttype(), expected, "case {num:?}");
    }
}

#[test]
fn test_single_quotes_are_strings() {
    let st = parse1("'foo'");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].ttype(), Some(TokenType::StringSingle));
}

#[test]
fn test_double_quotes_are_identifiers() {
    let st = parse1(r#""foo""#);
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].kind(), Kind::Identifier);
}

#[test]
fn test_single_quotes_with_linebreaks() {
    // issue118
    let st = parse1("'f\nf'");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].ttype(), Some(TokenType::StringSingle));
}

#[test]
fn test_sqlite_identifiers() {
    // Make sure we still parse sqlite style escapes
    let st = parse1("[col1],[col2]");
    let p = st.tokens();
    let id_names: Vec<Option<String>> = p[0].get_identifiers().iter().map(|i| i.get_name()).collect();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].kind(), Kind::IdentifierList);
    assert_eq!(id_names, vec![Some("[col1]".to_string()), Some("[col2]".to_string())]);

    let st = parse1("[col1]+[col2]");
    let types: Vec<Option<TokenType>> = st.flatten().map(|t| t.ttype()).collect();
    assert_eq!(types, vec![Some(TokenType::Name), Some(TokenType::Operator), Some(TokenType::Name)]);
}

#[test]
fn test_simple_1d_array_index() {
    let st = parse1("col[1]");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].get_name().as_deref(), Some("col"));
    let indices = p[0].get_array_indices();
    assert_eq!(indices.len(), 1); // 1-dimensional index
    assert_eq!(indices[0].len(), 1); // index is single token
    assert_eq!(indices[0][0].value(), "1");
}

#[test]
fn test_2d_array_index() {
    let st = parse1("col[x][(y+1)*2]");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].get_name().as_deref(), Some("col"));
    assert_eq!(p[0].get_array_indices().len(), 2); // 2-dimensional index
}

#[test]
fn test_array_index_function_result() {
    let st = parse1("somefunc()[1]");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].get_array_indices().len(), 1);
}

#[test]
fn test_schema_qualified_array_index() {
    let st = parse1("schem.col[1]");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].get_parent_name().as_deref(), Some("schem"));
    assert_eq!(p[0].get_name().as_deref(), Some("col"));
    assert_eq!(p[0].get_array_indices()[0][0].value(), "1");
}

#[test]
fn test_aliased_array_index() {
    let st = parse1("col[1] x");
    let p = st.tokens();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].get_alias().as_deref(), Some("x"));
    assert_eq!(p[0].get_real_name().as_deref(), Some("col"));
    assert_eq!(p[0].get_array_indices()[0][0].value(), "1");
}

#[test]
fn test_array_literal() {
    // See issue #176
    let st = parse1("ARRAY[%s, %s]");
    assert_eq!(st.tokens().len(), 2);
    assert_eq!(st.flatten().count(), 7);
}

#[test]
fn test_typed_array_definition() {
    // array indices aren't grouped with built-ins, but make sure we can extract
    // identifier names
    let st = parse1("x int, y int[], z int");
    let names: Vec<Option<String>> = st
        .root()
        .sublists()
        .into_iter()
        .filter(|x| x.is_instance(Kind::Identifier))
        .map(|x| x.get_name())
        .collect();
    assert_eq!(names, vec![Some("x".to_string()), Some("y".to_string()), Some("z".to_string())]);
}

#[test]
fn test_single_line_comments() {
    // see issue178
    for s in ["select 1 -- foo", "select 1 # foo"] {
        let st = parse1(s);
        assert_eq!(st.tokens().len(), 5, "case {s:?}");
        assert_eq!(st.root().get(-1).unwrap().ttype(), Some(TokenType::CommentSingle), "case {s:?}");
    }
}

#[test]
fn test_names_and_special_names() {
    // see issue192
    for s in ["foo", "@foo", "#foo", "##foo"] {
        let st = parse1(s);
        assert_eq!(st.tokens().len(), 1, "case {s:?}");
        assert_eq!(st.tokens()[0].kind(), Kind::Identifier, "case {s:?}");
    }
}

#[test]
fn test_get_token_at_offset() {
    let st = parse1("select * from dual");
    let p = st.root();
    //               0123456789
    assert_eq!(p.get_token_at_offset(0), Some(p.tokens()[0]));
    assert_eq!(p.get_token_at_offset(1), Some(p.tokens()[0]));
    assert_eq!(p.get_token_at_offset(6), Some(p.tokens()[1]));
    assert_eq!(p.get_token_at_offset(7), Some(p.tokens()[2]));
    assert_eq!(p.get_token_at_offset(8), Some(p.tokens()[3]));
    assert_eq!(p.get_token_at_offset(9), Some(p.tokens()[4]));
    assert_eq!(p.get_token_at_offset(10), Some(p.tokens()[4]));
}

#[test]
fn test_pprint() {
    let st = parse1("select a0, b0, c0, d0, e0 from (select * from dual) q0 where 1=1 and 2=2");
    // Python writes `_pprint_tree(f=output)` to a StringIO; Rust returns the text.
    let output = st.pprint_tree();
    let pprint = [
        "|- 0 DML 'select'",
        "|- 1 Whitespace ' '",
        "|- 2 IdentifierList 'a0, b0...'",
        "|  |- 0 Identifier 'a0'",
        "|  |  `- 0 Name 'a0'",
        "|  |- 1 Punctuation ','",
        "|  |- 2 Whitespace ' '",
        "|  |- 3 Identifier 'b0'",
        "|  |  `- 0 Name 'b0'",
        "|  |- 4 Punctuation ','",
        "|  |- 5 Whitespace ' '",
        "|  |- 6 Identifier 'c0'",
        "|  |  `- 0 Name 'c0'",
        "|  |- 7 Punctuation ','",
        "|  |- 8 Whitespace ' '",
        "|  |- 9 Identifier 'd0'",
        "|  |  `- 0 Name 'd0'",
        "|  |- 10 Punctuation ','",
        "|  |- 11 Whitespace ' '",
        "|  `- 12 Identifier 'e0'",
        "|     `- 0 Name 'e0'",
        "|- 3 Whitespace ' '",
        "|- 4 Keyword 'from'",
        "|- 5 Whitespace ' '",
        "|- 6 Identifier '(selec...'",
        "|  |- 0 Parenthesis '(selec...'",
        "|  |  |- 0 Punctuation '('",
        "|  |  |- 1 DML 'select'",
        "|  |  |- 2 Whitespace ' '",
        "|  |  |- 3 Wildcard '*'",
        "|  |  |- 4 Whitespace ' '",
        "|  |  |- 5 Keyword 'from'",
        "|  |  |- 6 Whitespace ' '",
        "|  |  |- 7 Identifier 'dual'",
        "|  |  |  `- 0 Name 'dual'",
        "|  |  `- 8 Punctuation ')'",
        "|  |- 1 Whitespace ' '",
        "|  `- 2 Identifier 'q0'",
        "|     `- 0 Name 'q0'",
        "|- 7 Whitespace ' '",
        "`- 8 Where 'where ...'",
        "   |- 0 Keyword 'where'",
        "   |- 1 Whitespace ' '",
        "   |- 2 Comparison '1=1'",
        "   |  |- 0 Integer '1'",
        "   |  |- 1 Comparison '='",
        "   |  `- 2 Integer '1'",
        "   |- 3 Whitespace ' '",
        "   |- 4 Keyword 'and'",
        "   |- 5 Whitespace ' '",
        "   `- 6 Comparison '2=2'",
        "      |- 0 Integer '2'",
        "      |- 1 Comparison '='",
        "      `- 2 Integer '2'",
        "",
    ]
    .join("\n");
    assert_eq!(output, pprint);
}

#[test]
fn test_wildcard_multiplication() {
    let st = parse1("select * from dual");
    assert_eq!(st.tokens()[2].ttype(), Some(TokenType::Wildcard));

    let st = parse1("select a0.* from dual a0");
    assert_eq!(st.tokens()[2].tokens()[2].ttype(), Some(TokenType::Wildcard));

    let st = parse1("select 1 * 2 from dual");
    assert_eq!(st.tokens()[2].tokens()[2].ttype(), Some(TokenType::Operator));
}

#[test]
fn test_stmt_tokens_parents() {
    // see issue 226
    let st = parse1("CREATE TABLE test();");
    let stmt = st.root();
    for token in stmt.tokens() {
        assert!(token.has_ancestor(stmt), "token {token:?}");
    }
}

#[test]
fn test_dbldollar_as_literal() {
    // see issue 277
    for (sql, is_literal) in [
        ("$$foo$$", true),
        ("$_$foo$_$", true),
        ("$token$ foo $token$", true),
        // don't parse inner tokens
        ("$_$ foo $token$bar$token$ baz$_$", true),
        ("$A$ foo $B$", false), // tokens don't match
    ] {
        let st = parse1(sql);
        if is_literal {
            assert_eq!(st.tokens().len(), 1, "case {sql:?}");
            assert_eq!(st.tokens()[0].ttype(), Some(TokenType::Literal), "case {sql:?}");
        } else {
            for token in st.tokens() {
                assert_ne!(token.ttype(), Some(TokenType::Literal), "case {sql:?}");
            }
        }
    }
}

#[test]
fn test_non_ascii() {
    let test_non_ascii = "insert into test (id, name) values (1, 'тест');";

    let s = test_non_ascii;
    let stmts = sqlparse::parse(s).unwrap();
    assert_eq!(stmts.len(), 1);
    let statement = &stmts[0];
    assert_eq!(statement.to_string(), s);
    // Python asserts `_pprint_tree()` (prints to stdout) returns None; here we
    // just make sure the dump works.
    assert!(!statement.pprint_tree().is_empty());

    // Python: `sqlparse.parse(s.encode('utf-8'), 'utf-8')`; the Rust API takes
    // &str, so decode the bytes first.
    let bytes = test_non_ascii.as_bytes().to_vec();
    let decoded = String::from_utf8(bytes).unwrap();
    let stmts = sqlparse::parse(&decoded).unwrap();
    assert_eq!(stmts.len(), 1);
    let statement = &stmts[0];
    assert_eq!(statement.to_string(), test_non_ascii);
    assert!(!statement.pprint_tree().is_empty());
}

#[test]
fn test_get_real_name() {
    // issue 369
    let stmts = sqlparse::parse("update a t set t.b=1").unwrap();
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0].tokens()[2].get_real_name().as_deref(), Some("a"));
    assert_eq!(stmts[0].tokens()[2].get_alias().as_deref(), Some("t"));
}

#[test]
fn test_get_real_name_multi_part_dotted() {
    // issue 332: for a fully-qualified name the real name is the component
    // after the *last* dot, not an intermediate one.
    let st = parse1("db.schema.tbl.col");
    let ident = st.tokens()[0];
    assert_eq!(ident.get_real_name().as_deref(), Some("col"));
    assert_eq!(ident.get_name().as_deref(), Some("col"));
    // the parent object still anchors on the first dot
    assert_eq!(ident.get_parent_name().as_deref(), Some("db"));

    let st = parse1("x.y.z AS w");
    let aliased = st.tokens()[0];
    assert_eq!(aliased.get_real_name().as_deref(), Some("z"));
    assert_eq!(aliased.get_alias().as_deref(), Some("w"));

    // two-part names and function calls stay correct
    assert_eq!(parse1("a.b").tokens()[0].get_real_name().as_deref(), Some("b"));
    assert_eq!(parse1("mydb.sch.func(1)").tokens()[0].get_real_name().as_deref(), Some("func"));
}

#[test]
fn test_from_subquery() {
    // issue 446
    let stmts = sqlparse::parse("from(select 1)").unwrap();
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0].tokens().len(), 2);
    assert_eq!(stmts[0].tokens()[0].value(), "from");
    assert_eq!(stmts[0].tokens()[0].ttype(), Some(TokenType::Keyword));

    let stmts = sqlparse::parse("from (select 1)").unwrap();
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0].tokens().len(), 3);
    assert_eq!(stmts[0].tokens()[0].value(), "from");
    assert_eq!(stmts[0].tokens()[0].ttype(), Some(TokenType::Keyword));
    assert_eq!(stmts[0].tokens()[1].ttype(), Some(TokenType::Whitespace));
}

#[test]
fn test_parenthesis() {
    use TokenType::*;
    let st = parse1("(\n\n1\n\n)");
    let types: Vec<Option<TokenType>> = st.tokens()[0].tokens().iter().map(|t| t.ttype()).collect();
    assert_eq!(
        types,
        [Punctuation, Newline, Newline, NumberInteger, Newline, Newline, Punctuation].map(Some).to_vec()
    );
    let st = parse1("(\n\n 1 \n\n)");
    let types: Vec<Option<TokenType>> = st.tokens()[0].tokens().iter().map(|t| t.ttype()).collect();
    assert_eq!(
        types,
        [Punctuation, Newline, Newline, Whitespace, NumberInteger, Whitespace, Newline, Newline, Punctuation]
            .map(Some)
            .to_vec()
    );
}

#[test]
fn test_configurable_keywords() {
    let sql = "select * from foo BACON SPAM EGGS;";
    let st = parse1(sql);
    let s = |v: &str| v.to_string();
    assert_eq!(
        non_ws(&st),
        vec![
            (Some(TokenType::KeywordDML), s("select")),
            (Some(TokenType::Wildcard), s("*")),
            (Some(TokenType::Keyword), s("from")),
            (None, s("foo BACON")),
            (None, s("SPAM EGGS")),
            (Some(TokenType::Punctuation), s(";")),
        ]
    );

    // Python mutates the default lexer singleton via
    // `Lexer.get_default_instance().add_keywords(...)` and resets it afterwards;
    // here a private custom lexer is used instead.
    let mut lx = Lexer::new();
    lx.add_keywords([
        ("BACON", TokenType::NameBuiltin),
        ("SPAM", TokenType::Keyword),
        ("EGGS", TokenType::Keyword),
    ]);
    let st = sqlparse::parse_with(&lx, sql).unwrap().into_iter().next().unwrap();

    assert_eq!(
        non_ws(&st),
        vec![
            (Some(TokenType::KeywordDML), s("select")),
            (Some(TokenType::Wildcard), s("*")),
            (Some(TokenType::Keyword), s("from")),
            (None, s("foo")),
            (Some(TokenType::NameBuiltin), s("BACON")),
            (Some(TokenType::Keyword), s("SPAM")),
            (Some(TokenType::Keyword), s("EGGS")),
            (Some(TokenType::Punctuation), s(";")),
        ]
    );
}

#[test]
fn test_regexp() {
    let stmts = sqlparse::parse("column REGEXP '.+static.+'").unwrap();
    assert_eq!(stmts.len(), 1);
    let t = stmts[0].tokens();
    assert_eq!(t[0].ttype(), Some(TokenType::Keyword));
    assert_eq!(t[0].value(), "column");

    assert_eq!(t[2].ttype(), Some(TokenType::OperatorComparison));
    assert_eq!(t[2].value(), "REGEXP");

    assert_eq!(t[4].ttype(), Some(TokenType::StringSingle));
    assert_eq!(t[4].value(), "'.+static.+'");
}

#[test]
fn test_regexp_binary() {
    let stmts = sqlparse::parse("column REGEXP BINARY '.+static.+'").unwrap();
    assert_eq!(stmts.len(), 1);
    let t = stmts[0].tokens();
    assert_eq!(t[0].ttype(), Some(TokenType::Keyword));
    assert_eq!(t[0].value(), "column");

    assert_eq!(t[2].ttype(), Some(TokenType::OperatorComparison));
    assert_eq!(t[2].value(), "REGEXP BINARY");

    assert_eq!(t[4].ttype(), Some(TokenType::StringSingle));
    assert_eq!(t[4].value(), "'.+static.+'");
}

#[test]
fn test_configurable_regex() {
    // Python clears the default lexer singleton, sets
    // SQL_REGEX[:38] + [my_regex] + SQL_REGEX[38:], re-adds a subset of the
    // keyword tables, and resets it afterwards. Here a private lexer is built.
    let mut lex = Lexer::empty();
    lex.set_rules(Builtin::DEFAULT.iter().map(|&b| Rule::Builtin(b)).collect());
    lex.insert_regex(38, r"ZORDER\s+BY\b", TokenType::Keyword).unwrap();
    lex.add_keywords(keywords::KEYWORDS_COMMON.iter().copied());
    lex.add_keywords(keywords::KEYWORDS_ORACLE.iter().copied());
    lex.add_keywords(keywords::KEYWORDS_PLPGSQL.iter().copied());
    lex.add_keywords(keywords::KEYWORDS_HQL.iter().copied());
    lex.add_keywords(keywords::KEYWORDS_MSACCESS.iter().copied());
    lex.add_keywords(keywords::KEYWORDS.iter().copied());

    let st = sqlparse::parse_with(&lex, "select * from foo zorder by bar;").unwrap().into_iter().next().unwrap();

    assert_eq!(non_ws(&st)[4], (Some(TokenType::Keyword), "zorder by".to_string()));
}

#[test]
fn test_json_operators() {
    for sql in [
        "->", "->>", "#>", "#>>", "@>", "<@",
        // leaving ? out for now, they're somehow ambiguous as placeholders
        // "?", "?|", "?&",
        "||", "-", "#-",
    ] {
        let p = sqlparse::parse(sql).unwrap();
        assert_eq!(p.len(), 1, "case {sql:?}");
        assert_eq!(p[0].tokens().len(), 1, "case {sql:?}");
        assert_eq!(p[0].tokens()[0].ttype(), Some(TokenType::Operator), "case {sql:?}");
    }
}
