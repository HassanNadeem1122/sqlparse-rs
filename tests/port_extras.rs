//! Tests for public API that upstream's suite doesn't reach, plus cases
//! the drift-canary audit flagged. Expected values were taken from Python
//! sqlparse 0.6.1, not written by hand.

use sqlparse_rs::filters::{OutputFilter, OutputLanguage, StmtFilter, StripCommentsFilter, TokenFilter};
use sqlparse_rs::grouping::Limits;
use sqlparse_rs::lexer::{Action, Rule};
use sqlparse_rs::{Case, FilterStack, FormatOptions, Kind, Lexer, Node, SqlParseError, TokenType as T};

fn names(toks: &[(T, &str)]) -> Vec<(String, String)> {
    toks.iter().map(|(t, v)| (t.path().replacen("Token.", "", 1), v.to_string())).collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

// -- Unicode character classes (generated from Python's `re`) -------------

#[test]
fn unicode_classes_match_python() {
    let cases: &[(&str, &[(&str, &str)])] = &[
        // U+00B2 is numeric but not a decimal digit: `\d` misses it, `\w` takes it.
        ("x\u{b2}", &[("Name", "x\u{b2}")]),
        // Arabic-Indic digit three is a decimal digit.
        ("\u{663}", &[("Literal.Number.Integer", "\u{663}")]),
        (
            "select 1\u{669}",
            &[("Keyword.DML", "select"), ("Text.Whitespace", " "), ("Literal.Number.Integer", "1\u{669}")],
        ),
        // U+001C is whitespace to Python, not to Rust's char::is_whitespace.
        ("a\u{1c}b", &[("Name", "a"), ("Text.Whitespace", "\u{1c}"), ("Name", "b")]),
        // Dotless i and long s fold into [A-Z] under IGNORECASE.
        (
            "select \u{131}d(1)",
            &[
                ("Keyword.DML", "select"),
                ("Text.Whitespace", " "),
                ("Name", "\u{131}d"),
                ("Punctuation", "("),
                ("Literal.Number.Integer", "1"),
                ("Punctuation", ")"),
            ],
        ),
        (
            "select \u{17f}um(x)",
            &[
                ("Keyword.DML", "select"),
                ("Text.Whitespace", " "),
                ("Name", "\u{17f}um"),
                ("Punctuation", "("),
                ("Name", "x"),
                ("Punctuation", ")"),
            ],
        ),
        // Kelvin sign.
        ("\u{212a}ey", &[("Name", "\u{212a}ey")]),
    ];
    for (sql, expected) in cases {
        assert_eq!(names(&sqlparse_rs::tokenize(sql)), pairs(expected), "input {sql:?}");
    }
}

// -- Lexer API -------------------------------------------------------------

#[test]
fn tokenize_into_matches_tokenize() {
    let sql = "select a, 'x''y' from t -- c\n/* m */ where $$q$$ = 1";
    let mut got = Vec::new();
    Lexer::default_instance().tokenize_into(sql, |t, v| got.push((t, v)));
    assert_eq!(got, sqlparse_rs::tokenize(sql));
}

#[test]
fn keyword_type_and_clear_keywords() {
    let mut lx = Lexer::new();
    assert_eq!(lx.keyword_type("select"), T::KeywordDML);
    assert_eq!(lx.keyword_type("SeLeCt"), T::KeywordDML);
    assert_eq!(lx.keyword_type("varchar"), T::NameBuiltin);
    assert_eq!(lx.keyword_type("no_such_word"), T::Name);
    lx.clear_keywords();
    assert_eq!(lx.keyword_type("select"), T::Name);
    let toks = lx.tokenize("select x");
    assert_eq!(toks[0], (T::Name, "select"));
}

#[test]
fn custom_rule_with_keyword_action() {
    // A rule list with one custom regex whose matches go through the
    // keyword lookup, like Python's PROCESS_AS_KEYWORD.
    let mut lx = Lexer::new();
    let word = Lexer::regex_rule(r"[a-z]+", Action::Keyword).unwrap();
    let space = Rule::Builtin(sqlparse_rs::lexer::Builtin::Whitespace);
    lx.set_rules(vec![space, word]);
    let toks = lx.tokenize("select foo");
    assert_eq!(toks, vec![(T::KeywordDML, "select"), (T::Whitespace, " "), (T::Name, "foo")]);
}

#[test]
fn format_with_custom_lexer() {
    let mut lx = Lexer::new();
    lx.add_keywords([("SPAM", T::Keyword)]);
    let opts = FormatOptions { keyword_case: Some(Case::Upper), ..Default::default() };
    assert_eq!(sqlparse_rs::format_with(&lx, "select spam from t", &opts).unwrap(), "SELECT SPAM FROM t");
    // The default lexer doesn't know SPAM.
    assert_eq!(sqlparse_rs::format("select spam from t", &opts).unwrap(), "SELECT spam FROM t");
}

#[test]
fn custom_rules_see_the_text_before_them() {
    // Python matches a rule with `pattern.match(text, pos)`, so `\b` and `^`
    // look at the whole text. Expected tokens are from Python 0.6.1 with
    // the same rule inserted at index 38.
    let mut lx = Lexer::new();
    lx.insert_regex(38, r"\bZORDER\s+BY\b", T::Keyword).unwrap();
    assert_eq!(
        lx.tokenize("0x1FZORDER BY"),
        vec![(T::NumberHexadecimal, "0x1F"), (T::Name, "ZORDER"), (T::Whitespace, " "), (T::Keyword, "BY")]
    );
    assert_eq!(
        lx.tokenize("x ZORDER BY y"),
        vec![(T::Name, "x"), (T::Whitespace, " "), (T::Keyword, "ZORDER BY"), (T::Whitespace, " "), (T::Name, "y")]
    );
    let mut lx = Lexer::new();
    lx.insert_regex(38, r"^GO\b", T::KeywordDDL).unwrap();
    assert_eq!(
        lx.tokenize("GO a GO"),
        vec![(T::KeywordDDL, "GO"), (T::Whitespace, " "), (T::Name, "a"), (T::Whitespace, " "), (T::Keyword, "GO")]
    );
}

#[test]
fn invalid_custom_rule_is_an_error() {
    let err = Lexer::new().insert_regex(0, "(unclosed", T::Keyword).unwrap_err();
    assert!(matches!(err, SqlParseError::InvalidPattern(_)), "{err:?}");
    assert!(err.to_string().starts_with("invalid pattern: "));
}

// -- Grouping limits ---------------------------------------------------------

#[test]
fn limits_default_to_python_values() {
    assert_eq!(Lexer::new().limits(), Limits { max_depth: Some(100), max_tokens: Some(10000) });
}

#[test]
fn max_tokens_error_and_override() {
    let sql = format!("SELECT {} FROM t", (0..15000).map(|i| format!("c{i}")).collect::<Vec<_>>().join(", "));
    assert_eq!(sqlparse_rs::parse(&sql).unwrap_err(), SqlParseError::MaxTokens(10000));
    let mut lx = Lexer::new();
    lx.set_limits(Limits { max_tokens: None, ..Limits::default() });
    let stmts = sqlparse_rs::parse_with(&lx, &sql).unwrap();
    let list = stmts[0].tokens().into_iter().find(|t| t.kind() == Kind::IdentifierList).unwrap();
    assert_eq!(list.get_identifiers().len(), 15000);
}

#[test]
fn max_depth_override() {
    let sql = format!("SELECT {}1{}", "(".repeat(8), ")".repeat(8));
    assert!(sqlparse_rs::parse(&sql).is_ok());
    let mut lx = Lexer::new();
    lx.set_limits(Limits { max_depth: Some(5), ..Limits::default() });
    assert_eq!(sqlparse_rs::parse_with(&lx, &sql).unwrap_err(), SqlParseError::MaxDepth(5));
    assert_eq!(SqlParseError::MaxDepth(5).to_string(), "Maximum grouping depth exceeded (5).");
}

#[test]
fn unlimited_depth_still_cannot_overflow_the_stack() {
    // With max_depth disabled, deep nesting must end in an error, not a
    // stack overflow, even on a small (1 MiB, Windows main-thread size) stack.
    let handle = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let mut lx = Lexer::new();
            lx.set_limits(Limits { max_depth: None, max_tokens: None });
            let sql = format!("SELECT {}1{}", "(".repeat(5000), ")".repeat(5000));
            sqlparse_rs::parse_with(&lx, &sql).map(|_| ()).unwrap_err()
        })
        .unwrap();
    let err = handle.join().expect("no stack overflow");
    assert_eq!(err, SqlParseError::Recursion);
    assert_eq!(err.to_string(), "Maximum recursion depth exceeded");
}

// -- Tree API ------------------------------------------------------------------

#[test]
fn if_block_inside_begin() {
    let stmts = sqlparse_rs::parse("CREATE FUNCTION f() BEGIN IF x > 1 THEN SELECT 1; END IF; END").unwrap();
    assert_eq!(stmts.len(), 1);
    let begin = stmts[0].tokens().last().copied().unwrap();
    assert_eq!(begin.kind(), Kind::Begin);
    let kinds: Vec<Kind> = begin.tokens().iter().map(Node::kind).collect();
    assert_eq!(kinds, [Kind::Token, Kind::Token, Kind::If, Kind::Token, Kind::Token, Kind::Token]);
    assert_eq!(begin.tokens()[2].to_string(), "IF x > 1 THEN SELECT 1; END IF");
}

#[test]
fn comment_is_multiline() {
    let stmts = sqlparse_rs::parse("/* a */\nselect 1").unwrap();
    let c = stmts[0].tokens()[0];
    assert_eq!(c.kind(), Kind::Comment);
    assert!(c.is_multiline());
    let stmts = sqlparse_rs::parse("-- a\nselect 1").unwrap();
    let c = stmts[0].tokens()[0];
    assert_eq!(c.kind(), Kind::Comment);
    assert!(!c.is_multiline());
}

#[test]
fn token_prev_and_next() {
    let stmts = sqlparse_rs::parse("select a from b").unwrap();
    let root = stmts[0].root();
    let (i, from) = root.token_next_by_match(T::Keyword, &["FROM"]).unwrap();
    assert_eq!(root.token_prev(i, true, false).unwrap().1.to_string(), "a");
    assert_eq!(root.token_prev(i, false, false).unwrap().1.to_string(), " ");
    assert_eq!(root.token_next(i, true, false).unwrap().1.to_string(), "b");
    assert!(root.token_prev(0, true, false).is_none());
    assert_eq!(from.normalized(), "FROM");
}

#[test]
fn tree_editing_keeps_python_semantics() {
    let mut stmts = sqlparse_rs::parse("select a from b").unwrap();
    let stmt = &mut stmts[0];
    let root = stmt.root_id();
    let t = stmt.tree_mut();
    // Rename a keyword's value: normalized keeps the value it was created with.
    let (_, from) = t.token_next_by(root, None, |t, id| t.node(id).match_(T::Keyword, &["FROM"])).unwrap();
    t.set_value(from, "FROM".into());
    assert_eq!(t.node(from).normalized(), "FROM");
    // Changing the type does not recompute is_keyword (Python assigns ttype the same way).
    t.set_ttype(from, T::Name);
    assert!(t.node(from).is_keyword());
    // Insert a comment before FROM; the parent link is set.
    let idx = t.token_index(root, from);
    let c = t.new_token(T::CommentMultiline, "/*x*/");
    t.insert_before(root, idx, c);
    assert_eq!(t.parent(c), Some(root));
    assert_eq!(stmt.to_string(), "select a /*x*/FROM b");
}

#[test]
fn token_matching_and_not_matching_start_at_idx() {
    // Values from Python 0.6.1 on the same statement.
    let stmts = sqlparse_rs::parse("select a from b").unwrap();
    let root = stmts[0].root();
    let kw = |n: Node| n.is_keyword();
    assert_eq!(root.token_matching(0, kw).unwrap().to_string(), "select");
    assert_eq!(root.token_matching(1, kw).unwrap().to_string(), "from");
    assert!(root.token_matching(7, kw).is_none());
    let (i, t) = root.token_not_matching(0, |n| n.is_keyword() || n.is_whitespace()).unwrap();
    assert_eq!((i, t.to_string().as_str()), (2, "a"));
    assert!(root.token_not_matching(0, |_| true).is_none());
}

#[test]
fn match_regex_is_lazy_like_python() {
    let mut t = sqlparse_rs::Tree::default();
    let id = t.new_token(T::Keyword, "from");
    let tok = t.node(id);
    // Type mismatch: False, the bad pattern is never compiled.
    assert_eq!(tok.match_regex(T::Name, &["(bad"]), Ok(false));
    // A match before the bad pattern wins.
    assert_eq!(tok.match_regex(T::Keyword, &["FR", "(bad"]), Ok(true));
    // Reaching the bad pattern is an error (Python: re.error), not a panic.
    assert!(tok.match_regex(T::Keyword, &["(bad"]).is_err());
}

#[test]
fn nested_begin_blocks_report_the_same_error_as_python() {
    // BEGIN blocks are grouped without recursion, so they reach the first
    // tree-walking passes at any depth. Python 0.6.1 run as a plain script
    // on the same inputs: up to 989 levels hit the depth limit, 990 and
    // more hit the recursion limit.
    let nested = |n: usize| "BEGIN ".repeat(n) + &"END ".repeat(n);
    for n in [101, 900, 989] {
        assert_eq!(sqlparse_rs::parse(&nested(n)).unwrap_err(), SqlParseError::MaxDepth(100), "{n} levels");
    }
    for n in [990, 995, 1200] {
        assert_eq!(sqlparse_rs::parse(&nested(n)).unwrap_err(), SqlParseError::Recursion, "{n} levels");
    }
}

#[test]
fn out_of_range_indexes_do_not_panic() {
    let mut stmts = sqlparse_rs::parse("a b c").unwrap();
    let stmt = &mut stmts[0];
    let root = stmt.root_id();
    // Python's `tlist.insert_before(99, tok)` appends, because list.insert clamps.
    let t = stmt.tree_mut();
    let z = t.new_token(T::Name, "z");
    t.insert_before(root, 99, z);
    assert_eq!(t.children(root).last(), Some(&z));
    assert_eq!(stmt.to_string(), "a b cz");
    // Past the end, token_prev starts from the last child and token_next finds nothing.
    let node = stmt.root();
    assert_eq!(node.token_prev(99, true, false).unwrap().1.to_string(), "z");
    assert!(node.token_next(99, true, false).is_none());
}

#[test]
fn node_accessors() {
    let stmts = sqlparse_rs::parse("select a\nfrom b").unwrap();
    let stmt = &stmts[0];
    let root = stmt.root();
    let (_, ident) = root.token_next_by_kind(&[Kind::Identifier]).unwrap();
    let name = ident.tokens()[0];
    assert_eq!(name.parent(), Some(ident));
    assert_eq!(ident.parent(), Some(root));
    assert!(root.parent().is_none());
    assert!(std::ptr::eq(name.tree(), stmt.tree()));
    assert_eq!(stmt.tree().node(name.id()), name);
    let newline = root.tokens().into_iter().find(|t| t.is_newline()).unwrap();
    assert_eq!((newline.ttype(), newline.is_whitespace()), (Some(T::Newline), true));
    // An empty value list matches on type alone, as in `match_`.
    assert_eq!(root.token_next_by_match(T::Keyword, &[]).unwrap().1.value(), "from");
}

#[test]
fn children_mut_edits_the_raw_list() {
    let mut stmts = sqlparse_rs::parse("select a").unwrap();
    let stmt = &mut stmts[0];
    let root = stmt.root_id();
    stmt.tree_mut().children_mut(root).truncate(1);
    assert_eq!(stmt.to_string(), "select");
}

#[test]
fn group_tokens_caches_value() {
    let mut stmts = sqlparse_rs::parse("select a , b").unwrap();
    let stmt = &mut stmts[0];
    let root = stmt.root_id();
    let t = stmt.tree_mut();
    let n = t.children(root).len();
    let g = t.group_tokens(root, Kind::TokenList, 0, n - 1, true, false);
    assert_eq!(t.children(root), &[g]);
    assert_eq!(t.node(g).value(), "select a , b");
}

// -- Formatter API ---------------------------------------------------------

#[test]
fn validate_options_messages() {
    use sqlparse_rs::formatter::validate_options;
    let err = |o: FormatOptions| validate_options(&o).unwrap_err().to_string();
    assert_eq!(
        err(FormatOptions { indent_width: Some(0), ..Default::default() }),
        "indent_width requires a positive integer"
    );
    assert_eq!(
        err(FormatOptions { truncate_strings: Some(1), ..Default::default() }),
        "Invalid value for truncate_strings: 1"
    );
    assert_eq!(
        err(FormatOptions { right_margin: Some(9), ..Default::default() }),
        "right_margin requires an integer > 10"
    );
    assert!(validate_options(&FormatOptions::default()).is_ok());
}

#[test]
fn indent_after_first_and_indent_columns() {
    let o = FormatOptions { reindent: true, indent_after_first: true, ..Default::default() };
    assert_eq!(
        sqlparse_rs::format("select a, b from t where x = 1 and y = 2", &o).unwrap(),
        "select a,\n       b\n  from t\n  where x = 1\n    and y = 2"
    );
    let o = FormatOptions { indent_columns: true, indent_width: Some(4), ..Default::default() };
    assert_eq!(sqlparse_rs::format("select a, b, c from t", &o).unwrap(), "select\n    a,\n    b,\n    c\nfrom t");
}

#[test]
fn custom_filter_stack() {
    let mut stack = FilterStack::new();
    stack.enable_grouping();
    stack.add_preprocess(TokenFilter::KeywordCase(Case::Upper));
    stack.add_stmtprocess(StmtFilter::StripComments(StripCommentsFilter));
    stack.add_postprocess(OutputFilter::with_varname(OutputLanguage::Python, "q"));
    let mut out = Vec::new();
    stack
        .run(Lexer::default_instance(), "select 1 -- one\n; select 2", |s| {
            out.push(s.to_string());
            Ok(())
        })
        .unwrap();
    // Same pipeline built by hand in Python 0.6.1.
    assert_eq!(out, ["q = ('SELECT 1  '\n     '; ')", "\nq2 = 'SELECT 2'"]);
}

#[test]
fn output_php() {
    let o = FormatOptions { output_format: Some(OutputLanguage::Php), ..Default::default() };
    assert_eq!(sqlparse_rs::format("select * from t", &o).unwrap(), "$sql = \"select * from t\";");
}

// -- CLI encodings (need the `sqlformat` binary) ----------------------------

#[cfg(feature = "cli")]
mod cli_encodings {

    fn sqlformat(args: &[&str]) -> std::process::Output {
        std::process::Command::new(env!("CARGO_BIN_EXE_sqlformat")).args(args).output().unwrap()
    }

    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sqlparse-rs-extras-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn cli_latin1_is_byte_for_byte() {
        // Python's latin-1 maps 0x80..0x9F to U+0080..U+009F; WHATWG would give
        // the windows-1252 characters instead.
        let p = temp_file("latin1.sql", b"select \x80\x9f\xe9;");
        for enc in ["latin-1", "latin1", "ISO_8859_1", "iso-8859-1"] {
            let out = sqlformat(&[p.to_str().unwrap(), "--encoding", enc]);
            assert_eq!(out.status.code(), Some(0), "{enc}");
            assert_eq!(String::from_utf8(out.stdout).unwrap(), "select \u{80}\u{9f}\u{e9};", "{enc}");
        }
    }

    #[test]
    fn cli_latin1_in_place_round_trips() {
        let p = temp_file("latin1_inplace.sql", b"select   'caf\xe9'   from   t");
        let out = sqlformat(&[p.to_str().unwrap(), "--encoding", "latin-1", "--in-place", "-k", "upper"]);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(std::fs::read(&p).unwrap(), b"SELECT   'caf\xe9'   FROM   t");
    }

    #[test]
    fn cli_ascii_is_strict() {
        let p = temp_file("ascii.sql", b"select \xe9;");
        let out = sqlformat(&[p.to_str().unwrap(), "--encoding", "ascii"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("[ERROR] Failed to read"));
    }

    #[test]
    fn cli_cp1252_matches_python() {
        let p = temp_file("cp1252.sql", b"select \x80\x9f\xe9;");
        let out = sqlformat(&[p.to_str().unwrap(), "--encoding", "cp1252"]);
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "select \u{20ac}\u{178}\u{e9};");
        // 0x81 is undefined in Python's cp1252.
        let p = temp_file("cp1252_bad.sql", b"select \x81;");
        assert_eq!(sqlformat(&[p.to_str().unwrap(), "--encoding", "cp1252"]).status.code(), Some(1));
    }

    #[test]
    fn cli_unknown_encoding() {
        // Python raises LookupError (a traceback); the port reports it.
        let p = temp_file("plain.sql", b"select 1");
        let out = sqlformat(&[p.to_str().unwrap(), "--encoding", "no-such-codec"]);
        assert_eq!(out.status.code(), Some(1));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.starts_with("[ERROR] Failed to read") && err.contains("unknown encoding"), "{err}");
    }

    #[test]
    fn cli_utf8_sig_strips_bom() {
        let p = temp_file("bom.sql", b"\xef\xbb\xbfselect 1");
        let out = sqlformat(&[p.to_str().unwrap(), "--encoding", "utf-8-sig"]);
        assert_eq!(out.stdout, b"select 1");
        // Plain utf-8 keeps the BOM as U+FEFF, as Python does.
        let out = sqlformat(&[p.to_str().unwrap(), "--encoding", "utf-8"]);
        assert_eq!(out.stdout, "\u{feff}select 1".as_bytes());
    }
}
