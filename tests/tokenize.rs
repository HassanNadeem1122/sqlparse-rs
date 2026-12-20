//! Port of upstream tests/test_tokenize.py.

use sqlparse::lexer::tokenize;
use sqlparse::{Kind, TokenType as T, Tree};

#[test]
fn test_tokenize_simple() {
    let s = "select * from foo;";
    // Changed: Python checks the stream is a generator; Rust returns a Vec.
    let tokens = tokenize(s);
    assert_eq!(tokens.len(), 8);
    // Changed: `len(tokens[0]) == 2` is guaranteed by the tuple type.
    assert_eq!(tokens[0], (T::KeywordDML, "select"));
    assert_eq!(*tokens.last().unwrap(), (T::Punctuation, ";"));
}

#[test]
fn test_tokenize_backticks() {
    let s = "`foo`.`bar`";
    let tokens = tokenize(s);
    assert_eq!(tokens.len(), 3);
    assert_eq!(tokens[0], (T::Name, "`foo`"));
}

#[test]
fn test_tokenize_linebreaks() {
    // issue1
    for s in ["foo\nbar\n", "foo\rbar\r", "foo\r\nbar\r\n", "foo\r\nbar\n"] {
        let joined: String = tokenize(s).iter().map(|x| x.1).collect();
        assert_eq!(joined, s, "case {s:?}");
    }
}

#[test]
fn test_tokenize_inline_keywords() {
    // issue 7
    let tokens = tokenize("create created_foo");
    assert_eq!(tokens.len(), 3);
    assert_eq!(tokens[0].0, T::KeywordDDL);
    assert_eq!(tokens[2].0, T::Name);
    assert_eq!(tokens[2].1, "created_foo");
    let tokens = tokenize("enddate");
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].0, T::Name);
    let tokens = tokenize("join_col");
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].0, T::Name);
    let tokens = tokenize("left join_col");
    assert_eq!(tokens.len(), 3);
    assert_eq!(tokens[2].0, T::Name);
    assert_eq!(tokens[2].1, "join_col");
}

#[test]
fn test_tokenize_negative_numbers() {
    let tokens = tokenize("values(-1)");
    assert_eq!(tokens.len(), 4);
    assert_eq!(tokens[2].0, T::NumberInteger);
    assert_eq!(tokens[2].1, "-1");
}

#[test]
fn test_token_str() {
    // Changed: Python uses ttype None; Rust tokens always have a type, so use Text.
    let mut t = Tree::default();
    let id = t.new_token(T::Text, "FoO");
    assert_eq!(t.node(id).to_string(), "FoO");
}

#[test]
fn test_token_repr() {
    // Changed: Rust Debug is Python's repr minus the " at 0x..." address.
    let mut t = Tree::default();
    let id = t.new_token(T::Keyword, "foo");
    assert!(format!("{:?}", t.node(id)).starts_with("<Keyword 'foo'"));
    let id = t.new_token(T::Keyword, "1234567890");
    assert!(format!("{:?}", t.node(id)).starts_with("<Keyword '123456...'"));
}

#[test]
fn test_token_flatten() {
    let mut t = Tree::default();
    let id = t.new_token(T::Keyword, "foo");
    let token = t.node(id);
    // Changed: Python checks flatten() is a generator; Rust returns an iterator.
    let lgen: Vec<_> = token.flatten().collect();
    assert_eq!(lgen, vec![token]);
}

#[test]
fn test_tokenlist_repr() {
    let p = sqlparse::parse("foo, bar, baz").unwrap();
    let tst = "<IdentifierList 'foo, b...'";
    assert!(format!("{:?}", p[0].tokens()[0]).starts_with(tst));
}

#[test]
fn test_single_quotes() {
    let p = sqlparse::parse("'test'").unwrap();
    let tst = "<Single \"'test'\"";
    assert!(format!("{:?}", p[0].tokens()[0]).starts_with(tst));
}

#[test]
fn test_tokenlist_first() {
    let p = sqlparse::parse(" select foo").unwrap();
    let root = p[0].root();
    let first = root.token_first(true, false).unwrap();
    assert_eq!(first.value(), "select");
    assert_eq!(root.token_first(false, false).unwrap().value(), " ");
    let mut t = Tree::default();
    let empty = t.new_group(Kind::TokenList, vec![]);
    assert!(t.node(empty).token_first(true, false).is_none());
}

#[test]
fn test_tokenlist_token_matching() {
    let mut t = Tree::default();
    let t1 = t.new_token(T::Keyword, "foo");
    let t2 = t.new_token(T::Punctuation, ",");
    let x = t.new_group(Kind::TokenList, vec![t1, t2]);
    let x = t.node(x);
    // Changed: token_matching(funcs, idx) is crate-private; token_next_by_type
    // is the public `token_next_by(t=...)` (starts at index 0).
    assert_eq!(x.token_next_by_type(T::Keyword).unwrap().1, t.node(t1));
    assert_eq!(x.token_next_by_type(T::Punctuation).unwrap().1, t.node(t2));
    // Changed: no public matcher with a start index; emulate starting at 1.
    assert!(x.tokens()[1..].iter().find(|n| n.ttype() == Some(T::Keyword)).is_none());
}

#[test]
fn test_stream_simple() {
    // Changed: Python reads a StringIO stream three times; Rust tokenizes a &str.
    let stream = "SELECT 1; SELECT 2;";
    assert_eq!(tokenize(stream).len(), 9);
    assert_eq!(tokenize(stream).len(), 9);
    assert_eq!(tokenize(stream).len(), 9);
}

#[test]
fn test_stream_error() {
    // Changed: StringIO stream -> &str.
    let tokens = tokenize("FOOBAR{");
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[1].0, T::Error);
}

#[test]
fn test_parse_join() {
    for expr in [
        "JOIN",
        "LEFT JOIN",
        "LEFT OUTER JOIN",
        "FULL OUTER JOIN",
        "NATURAL JOIN",
        "CROSS JOIN",
        "STRAIGHT JOIN",
        "INNER JOIN",
        "LEFT INNER JOIN",
    ] {
        let p = sqlparse::parse(&format!("{expr} foo")).unwrap();
        let toks = p[0].tokens();
        assert_eq!(toks.len(), 3, "case {expr:?}");
        assert_eq!(toks[0].ttype(), Some(T::Keyword), "case {expr:?}");
    }
}

#[test]
fn test_parse_union() {
    // issue294
    let p = sqlparse::parse("UNION ALL").unwrap();
    let toks = p[0].tokens();
    assert_eq!(toks.len(), 1);
    assert_eq!(toks[0].ttype(), Some(T::Keyword));
}

#[test]
fn test_parse_endifloop() {
    for s in ["END IF", "END   IF", "END\t\nIF", "END LOOP", "END   LOOP", "END\t\nLOOP"] {
        let p = sqlparse::parse(s).unwrap();
        let toks = p[0].tokens();
        assert_eq!(toks.len(), 1, "case {s:?}");
        assert_eq!(toks[0].ttype(), Some(T::Keyword), "case {s:?}");
    }
}

#[test]
fn test_parse_order() {
    // issue487
    for s in [
        "ASC",
        "DESC",
        "NULLS FIRST",
        "NULLS LAST",
        "ASC NULLS FIRST",
        "ASC NULLS LAST",
        "DESC NULLS FIRST",
        "DESC NULLS LAST",
    ] {
        let p = sqlparse::parse(s).unwrap();
        let toks = p[0].tokens();
        assert_eq!(toks.len(), 1, "case {s:?}");
        assert_eq!(toks[0].ttype(), Some(T::KeywordOrder), "case {s:?}");
    }
}

#[test]
fn test_parse_identifiers() {
    for s in ["foo", "Foo", "FOO", "v$name" /* issue291 */] {
        let p = sqlparse::parse(s).unwrap();
        let toks = p[0].tokens();
        assert_eq!(toks.len(), 1, "case {s:?}");
        let token = toks[0];
        assert_eq!(token.to_string(), s, "case {s:?}");
        assert!(token.is_instance(Kind::Identifier), "case {s:?}");
    }
}

#[test]
fn test_parse_group_by() {
    let p = sqlparse::parse("GROUP BY").unwrap();
    let toks = p[0].tokens();
    assert_eq!(toks.len(), 1);
    assert_eq!(toks[0].ttype(), Some(T::Keyword));
}

#[test]
fn test_parse_order_by() {
    let p = sqlparse::parse("ORDER BY").unwrap();
    let toks = p[0].tokens();
    assert_eq!(toks.len(), 1);
    assert_eq!(toks[0].ttype(), Some(T::Keyword));
}

#[test]
fn test_parse_window_as() {
    let p = sqlparse::parse("WINDOW w AS").unwrap();
    let toks = p[0].tokens();
    assert_eq!(toks.len(), 5);
    assert_eq!(toks[0].ttype(), Some(T::Keyword));
}

#[test]
fn test_like_and_ilike_parsed_as_comparisons() {
    for s in ["LIKE", "ILIKE", "NOT LIKE", "NOT ILIKE", "NOT   LIKE", "NOT    ILIKE"] {
        let p = sqlparse::parse(s).unwrap();
        let toks = p[0].tokens();
        assert_eq!(toks.len(), 1, "case {s:?}");
        assert_eq!(toks[0].ttype(), Some(T::OperatorComparison), "case {s:?}");
    }
}

#[test]
fn test_near_like_and_ilike_parsed_appropriately() {
    for s in ["LIKEaaa", "bILIKE", "aaILIKEbb", "NOTLIKE", "NOTILIKE"] {
        let p = sqlparse::parse(s).unwrap();
        let toks = p[0].tokens();
        assert_eq!(toks.len(), 1, "case {s:?}");
        assert!(toks[0].is_instance(Kind::Identifier), "case {s:?}");
    }
}

#[test]
fn test_parse_tzcast() {
    // Upstream parametrizes this test with a single case.
    #[allow(clippy::single_element_loop)]
    for s in ["AT TIME ZONE 'UTC'"] {
        let p = sqlparse::parse(s).unwrap();
        let toks = p[0].tokens();
        assert_eq!(toks.len(), 1, "case {s:?}");
        assert_eq!(toks[0].ttype(), Some(T::KeywordTZCast), "case {s:?}");
    }
}

#[test]
fn test_cli_commands() {
    let p = sqlparse::parse("\\copy").unwrap();
    let toks = p[0].tokens();
    assert_eq!(toks.len(), 1);
    assert_eq!(toks[0].ttype(), Some(T::Command));
}

#[test]
fn test_delimiters_in_strings_and_comments() {
    // A "/*", "*/" or "$$" that merely looks like a delimiter because it
    // sits inside a string literal or behind a "--" comment must not
    // consume the closing delimiter of the next real one.
    let cases: &[(&str, (T, &str))] = &[
        ("SELECT '/*' FROM t; /* c */ SELECT 1", (T::CommentMultiline, "/* c */")),
        ("SELECT '*/' FROM t; /* c */ SELECT 1", (T::CommentMultiline, "/* c */")),
        ("SELECT '/*+' FROM t; /*+ h */ SELECT 1", (T::CommentMultilineHint, "/*+ h */")),
        ("-- /*\n/* c */ SELECT 1", (T::CommentMultiline, "/* c */")),
        ("SELECT \"/*\" FROM t; /* c */ SELECT 1", (T::CommentMultiline, "/* c */")),
        ("SELECT '$$' FROM t, $$x$$", (T::Literal, "$$x$$")),
        ("-- $$\nDO $$ BEGIN NULL; END $$", (T::Literal, "$$ BEGIN NULL; END $$")),
        ("SELECT '$t$' FROM t, $t$x$t$", (T::Literal, "$t$x$t$")),
        // The closing delimiter may start inside the match of the opening one.
        ("SELECT $$$$", (T::Literal, "$$$$")),
        ("SELECT $$$a$$", (T::Literal, "$$$a$$")),
    ];
    for (sql, expected) in cases {
        let toks = tokenize(sql);
        assert!(toks.contains(expected), "case {sql:?}: {expected:?} not in {toks:?}");
    }
}
