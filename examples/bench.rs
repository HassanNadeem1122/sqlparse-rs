//! Time the Rust port on the benchmark inputs; same method as
//! tools/bench/bench.py (calibrated loops, best of `repeat` samples).
//!
//! cargo run --release --example bench > rust.json

use std::hint::black_box;
use std::time::Instant;

use sqlparse::{Case, FormatOptions};

type Op = fn(&str) -> bool;

fn op_tokenize(s: &str) -> bool {
    !black_box(sqlparse::tokenize(s)).is_empty()
}
fn op_split(s: &str) -> bool {
    !black_box(sqlparse::split(s)).is_empty()
}
fn op_parse(s: &str) -> bool {
    black_box(sqlparse::parse(s)).is_ok()
}
fn op_format(s: &str) -> bool {
    black_box(sqlparse::format(s, &FormatOptions::default())).is_ok()
}
fn op_format_reindent(s: &str) -> bool {
    let o = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
    black_box(sqlparse::format(s, &o)).is_ok()
}

fn timeit(f: Op, arg: &str, budget: f64, repeat: usize) -> f64 {
    // Warm-up: builds the lazily initialised lexer and regex tables, which
    // a long-running Python process would also have done already.
    f(arg);
    let t0 = Instant::now();
    f(arg);
    let one = t0.elapsed().as_secs_f64().max(1e-7);
    let loops = ((budget / repeat as f64 / one) as usize).max(1);
    let mut best = f64::INFINITY;
    for _ in 0..repeat {
        let t0 = Instant::now();
        for _ in 0..loops {
            f(arg);
        }
        best = best.min(t0.elapsed().as_secs_f64() / loops as f64);
    }
    best
}

/// The error message an operation returns on this input, if any.
fn error_of(op: &str, s: &str) -> Option<String> {
    let r = match op {
        "parse" => sqlparse::parse(s).map(|_| ()),
        "format" => sqlparse::format(s, &FormatOptions::default()).map(|_| ()),
        "format_reindent" => {
            let o = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
            sqlparse::format(s, &o).map(|_| ())
        }
        _ => Ok(()),
    };
    r.err().map(|e| e.to_string())
}

fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/bench/inputs");
    let mut names: Vec<_> =
        std::fs::read_dir(dir).expect("run make_inputs.py first").flatten().map(|e| e.file_name()).collect();
    names.sort();
    // Optional filter: only inputs whose name contains this substring.
    // Optional args: <input substring> <op name> <budget secs> <repeat>.
    // The alternating driver (tools/bench/run_all.py) uses all four to take
    // one short sample at a time.
    let args: Vec<String> = std::env::args().collect();
    if let Some(f) = args.get(1) {
        names.retain(|n| n.to_string_lossy().contains(f.as_str()));
    }
    let only_op = args.get(2).cloned();
    let budget: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let repeat: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(5);
    let ops: [(&str, Op); 5] = [
        ("tokenize", op_tokenize),
        ("split", op_split),
        ("parse", op_parse),
        ("format", op_format),
        ("format_reindent", op_format_reindent),
    ];
    let mut rows = Vec::new();
    for name in names {
        let name = name.to_string_lossy().to_string();
        let text = std::fs::read_to_string(format!("{dir}/{name}")).expect("read");
        for (op, f) in ops {
            if only_op.as_deref().is_some_and(|o| o != op) {
                continue;
            }
            let error = error_of(op, &text);
            let secs = timeit(f, &text, budget, repeat);
            eprintln!("{name:<20} {op:<16} {secs:.6} {error:?}");
            rows.push(serde_json::json!({
                "input": name, "chars": text.chars().count(), "op": op, "secs": secs, "error": error
            }));
        }
    }
    let out = serde_json::json!({"impl": "rust", "version": sqlparse::VERSION, "results": rows});
    println!("{}", serde_json::to_string_pretty(&out).expect("json"));
}
