//! Scaling probe: time parse() and three format() layouts on
//! `IN ((1, 2), (2, 4), ...)` lists of growing size.
//!
//! Tuple lists stay on one line when reindented, which makes them the
//! worst case for the line-width lookup in `ReindentFilter`. Use this to
//! see how a change affects scaling, not for the published numbers.
//!
//! cargo run --release --example probe

use std::time::Instant;

use sqlparse_rs::grouping::Limits;
use sqlparse_rs::{FormatOptions, Lexer};

const REPS: usize = 5;

fn input(n: usize) -> String {
    let tuples: Vec<String> = (1..=n).map(|i| format!("({i}, {})", i * 2)).collect();
    format!("SELECT id FROM table1 WHERE (col1, col2) IN ({})", tuples.join(", "))
}

/// Best of `REPS` runs. The closure must succeed: timing an error path
/// would look like a speedup.
fn time(label: &str, n: usize, mut run: impl FnMut() -> bool) {
    let mut best = f64::INFINITY;
    for _ in 0..REPS {
        let t0 = Instant::now();
        assert!(run(), "{label} failed at n={n}");
        best = best.min(t0.elapsed().as_secs_f64());
    }
    println!("{n:>5} {label:<18} {:>9.2} ms", best * 1e3);
}

fn main() {
    // 2,000+ tuples exceed the default 10,000-token limit.
    let mut lexer = Lexer::new();
    lexer.set_limits(Limits { max_tokens: None, ..Limits::default() });
    for n in [500, 1000, 2000, 4000] {
        let sql = input(n);
        time("parse", n, || sqlparse_rs::parse_with(&lexer, &sql).is_ok());
        for (label, o) in [
            ("strip_whitespace", FormatOptions { strip_whitespace: true, ..Default::default() }),
            ("reindent", FormatOptions { reindent: true, ..Default::default() }),
            ("reindent_aligned", FormatOptions { reindent_aligned: true, ..Default::default() }),
        ] {
            time(label, n, || sqlparse_rs::format_with(&lexer, &sql, &o).is_ok());
        }
    }
}
