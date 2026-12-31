//! Properties that must hold for any input, checked on seeded random
//! strings. These need no Python: they catch panics, lost text and stack
//! overflows, which the differential harness only catches on its own corpus.

use std::panic::{catch_unwind, AssertUnwindSafe};

use sqlparse_rs::grouping::Limits;
use sqlparse_rs::utils::py_isspace;
use sqlparse_rs::{Case, FormatOptions, Lexer, OutputLanguage, SqlParseError};

/// xorshift64*: small, seeded, good enough to pick fragments.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const FRAGMENTS: &[&str] = &[
    "select",
    "SELECT",
    "from",
    "where",
    "and",
    "or",
    "as",
    "in",
    "case",
    "when",
    "then",
    "else",
    "end",
    "end if",
    "begin",
    "declare",
    "join",
    "left outer join",
    "group by",
    "order by",
    "union all",
    "values",
    "insert into",
    "update",
    "set",
    "create or replace",
    "table",
    "if",
    "for",
    "loop",
    "end loop",
    "over",
    "between",
    "like",
    "not null",
    "go",
    "GO 2",
    "a",
    "b",
    "foo",
    "t1.c",
    "x.y.z",
    "\"q\"",
    "`b`",
    "[s]",
    "@v",
    "#t",
    ":p",
    "?",
    "%s",
    "$1",
    "1",
    "-2",
    "3.5",
    ".5",
    "1.",
    "1e9",
    "0xFF",
    "12ab",
    "'s'",
    "'it''s'",
    "'a\\'b'",
    "'",
    "\"",
    "$$",
    "$t$",
    "/*",
    "*/",
    "/*+",
    "--",
    "-- c\n",
    "# c\n",
    "=",
    "<>",
    "<=",
    "+",
    "-",
    "*",
    "/",
    "||",
    "->",
    "->>",
    "::",
    ":=",
    "(",
    ")",
    "(",
    ")",
    ",",
    ",",
    ";",
    ";",
    ".",
    "[",
    "]",
    " ",
    " ",
    " ",
    "  ",
    "\n",
    "\n",
    "\r\n",
    "\r",
    "\t",
    "\\",
    "\u{1c}",
    "\u{a0}",
    "\u{2028}",
    "é",
    "ß",
    "ı",
    "ſ",
    "²",
    "٣",
    "日本",
    "\u{0301}",
    "\u{feff}",
    "\u{10ffff}",
    "\0",
];

fn random_sql(rng: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..1 + rng.below(40) {
        if rng.below(12) == 0 {
            // Any Unicode scalar value, to exercise char-boundary handling.
            if let Some(c) = char::from_u32((rng.next() % 0x11_0000) as u32) {
                s.push(c);
            }
        } else {
            s.push_str(FRAGMENTS[rng.below(FRAGMENTS.len())]);
        }
    }
    s
}

fn option_sets() -> Vec<FormatOptions> {
    let d = FormatOptions::default;
    vec![
        d(),
        FormatOptions { reindent: true, ..d() },
        FormatOptions { reindent_aligned: true, ..d() },
        FormatOptions { strip_comments: true, use_space_around_operators: true, ..d() },
        FormatOptions { strip_whitespace: true, truncate_strings: Some(2), ..d() },
        FormatOptions { reindent: true, comma_first: true, wrap_after: 10, indent_width: Some(4), ..d() },
        FormatOptions { reindent: true, indent_columns: true, indent_tabs: true, compact: true, ..d() },
        FormatOptions { reindent: true, output_format: Some(OutputLanguage::Python), ..d() },
        FormatOptions { output_format: Some(OutputLanguage::Php), keyword_case: Some(Case::Capitalize), ..d() },
        FormatOptions { reindent_aligned: true, identifier_case: Some(Case::Upper), strip_comments: true, ..d() },
    ]
}

/// Runs `check` on `n` random inputs; a panic or a failed check reports
/// the input that caused it.
fn for_random_inputs(seed: u64, n: usize, check: impl Fn(&str) -> Result<(), String>) {
    let mut rng = Rng(seed);
    for i in 0..n {
        let sql = random_sql(&mut rng);
        match catch_unwind(AssertUnwindSafe(|| check(&sql))) {
            Ok(Ok(())) => {}
            Ok(Err(msg)) => panic!("input #{i} {sql:?}: {msg}"),
            Err(_) => panic!("input #{i} {sql:?}: panicked"),
        }
    }
}

#[test]
fn tokenize_loses_no_text() {
    for_random_inputs(1, 4000, |sql| {
        let joined: String = sqlparse_rs::tokenize(sql).iter().map(|(_, v)| *v).collect();
        (joined == sql).then_some(()).ok_or_else(|| format!("tokens rebuild to {joined:?}"))
    });
}

#[test]
fn tokens_are_never_empty() {
    for_random_inputs(2, 4000, |sql| {
        sqlparse_rs::tokenize(sql).iter().all(|(_, v)| !v.is_empty()).then_some(()).ok_or_else(|| "empty token".into())
    });
}

#[test]
fn parse_loses_no_text() {
    // The splitter drops a final statement that is only whitespace, so the
    // statements rebuild the input up to trailing whitespace.
    for_random_inputs(3, 3000, |sql| {
        let Ok(stmts) = sqlparse_rs::parse(sql) else { return Ok(()) };
        let joined: String = stmts.iter().map(|s| s.to_string()).collect();
        let rest = sql.strip_prefix(joined.as_str()).ok_or_else(|| format!("statements rebuild to {joined:?}"))?;
        rest.chars().all(py_isspace).then_some(()).ok_or_else(|| format!("dropped {rest:?}"))
    });
}

#[test]
fn cached_group_values_match_text_after_parse() {
    // Before any filter runs, a group's cached value equals its leaves.
    for_random_inputs(4, 2000, |sql| {
        let Ok(stmts) = sqlparse_rs::parse(sql) else { return Ok(()) };
        for stmt in &stmts {
            let mut stack = vec![stmt.root()];
            while let Some(node) = stack.pop() {
                if node.is_group() && node.value() != node.to_string() {
                    return Err(format!("{:?} caches {:?}", node.kind(), node.value()));
                }
                stack.extend(node.tokens());
            }
        }
        Ok(())
    });
}

#[test]
fn split_returns_trimmed_non_empty_statements() {
    for_random_inputs(5, 4000, |sql| {
        for piece in sqlparse_rs::split(sql) {
            if piece.is_empty() || piece.starts_with(py_isspace) || piece.ends_with(py_isspace) {
                return Err(format!("bad piece {piece:?}"));
            }
        }
        Ok(())
    });
}

#[test]
fn format_never_panics_and_only_fails_on_limits() {
    let sets = option_sets();
    for_random_inputs(6, 2500, |sql| {
        for (i, o) in sets.iter().enumerate() {
            match sqlparse_rs::format(sql, o) {
                Ok(_) | Err(SqlParseError::MaxDepth(_) | SqlParseError::MaxTokens(_)) => {}
                Err(e) => return Err(format!("option set {i}: unexpected error {e}")),
            }
        }
        Ok(())
    });
}

#[test]
fn plain_format_and_split_cannot_fail() {
    // No grouping runs without formatting options, so even input past the
    // grouping limits succeeds.
    let deep = format!("select {}1{}", "(".repeat(3000), ")".repeat(3000));
    let wide = format!("select {} from t", vec!["c"; 20000].join(", "));
    for sql in [deep, wide] {
        assert!(sqlparse_rs::format(&sql, &FormatOptions::default()).is_ok());
        assert_eq!(sqlparse_rs::split(&sql).len(), 1);
        assert!(sqlparse_rs::parse(&sql).is_err());
    }
}

/// Runs `f` on a thread with a 1 MiB stack, the size of the main thread on
/// Windows and the smallest default among the supported platforms.
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    on_stack(1 << 20, f)
}

fn on_stack<T: Send + 'static>(size: usize, f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(size).spawn(f).unwrap().join().expect("no stack overflow")
}

fn nested(open: &str, close: &str, depth: usize) -> String {
    format!("select {}1{} from t", open.repeat(depth), close.repeat(depth))
}

#[test]
fn deepest_allowed_nesting_fits_a_small_stack() {
    // The deepest nesting the default limits accept: 100 for brackets and
    // 99 for CASE (Python 0.6.1 draws both lines in the same place). Every
    // filter recurses over the tree, so run them all.
    let results = on_small_stack(|| {
        let mut out = Vec::new();
        for sql in [nested("(", ")", 100), nested("case when a then ", " end", 99), nested("[", "]", 100)] {
            for o in option_sets() {
                out.push(sqlparse_rs::format(&sql, &o).is_ok());
            }
        }
        out
    });
    assert!(results.iter().all(|ok| *ok), "{results:?}");
}

#[test]
fn nesting_with_limits_lifted_fits_a_small_stack() {
    // With max_depth off, the recursion ceiling is the only guard. The
    // deepest tree it lets through must still be safe to format.
    let results = on_small_stack(|| {
        let mut lexer = Lexer::new();
        lexer.set_limits(Limits { max_depth: None, max_tokens: None });
        let mut out = Vec::new();
        for depth in [400, 500, 501, 2000] {
            let sql = nested("(", ")", depth);
            for (i, o) in option_sets().iter().enumerate() {
                out.push((depth, i, sqlparse_rs::format_with(&lexer, &sql, o)));
            }
        }
        out
    });
    // Reaching this line without overflowing the stack is the main check.
    // Past the ceiling, every option set that groups must report it.
    // Option sets 0 and 8 set no option that needs the tree.
    let groups = |i: usize| ![0, 8].contains(&i);
    for (depth, i, result) in results {
        match result {
            Ok(_) => assert!(depth <= 500 || !groups(i), "depth {depth} accepted by option set {i}"),
            Err(e) => assert_eq!((e, depth > 500), (SqlParseError::Recursion, true), "depth {depth}, option set {i}"),
        }
    }
}

#[test]
fn nested_blocks_cannot_overflow_a_small_stack() {
    // BEGIN ... END nesting is grouped without recursion, so its depth is
    // bounded only by the token limit. The passes that walk the result
    // must stop at their ceiling, with the token limit on or off.
    let nested = |n: usize| "BEGIN ".repeat(n) + &"END ".repeat(n);
    let results = on_small_stack(move || {
        let mut unlimited = Lexer::new();
        unlimited.set_limits(Limits { max_depth: None, max_tokens: None });
        let mut out = Vec::new();
        for n in [100, 989, 2400, 20000] {
            let sql = nested(n);
            out.push((n, sqlparse_rs::parse(&sql).map(|_| ()), sqlparse_rs::parse_with(&unlimited, &sql).map(|_| ())));
        }
        out
    });
    let depth = Err(SqlParseError::MaxDepth(100));
    let recursion = Err(SqlParseError::Recursion);
    let tokens = Err(SqlParseError::MaxTokens(10000));
    assert_eq!(
        results,
        [
            (100, Ok(()), Ok(())),
            (989, depth, recursion.clone()),
            (2400, recursion.clone(), recursion.clone()),
            (20000, tokens, recursion),
        ]
    );
}

#[test]
fn nested_blocks_fit_the_stack_of_an_alpine_thread() {
    // musl gives a thread 128 KiB. At the default limits nested blocks are
    // the only thing that goes deeper than 100 levels. A debug build needs
    // more room for the same calls.
    let size = if cfg!(debug_assertions) { 512 * 1024 } else { 128 * 1024 };
    let results = on_stack(size, || {
        [150, 989, 990, 2400].map(|n| {
            let sql = "BEGIN ".repeat(n) + &"END ".repeat(n);
            sqlparse_rs::parse(&sql).map(|_| ()).unwrap_err()
        })
    });
    let (depth, recursion) = (SqlParseError::MaxDepth(100), SqlParseError::Recursion);
    assert_eq!(results, [depth.clone(), depth, recursion.clone(), recursion]);
}
