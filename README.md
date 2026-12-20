# sqlparse-rs

A Rust port of [python-sqlparse](https://github.com/andialbrecht/sqlparse), the SQL splitter, parser and formatter that Django and many other Python tools depend on.

It produces the same tokens, the same parse tree and the same formatted text as Python sqlparse 0.6.1, byte for byte. It runs BENCH_HEADLINE.

```rust
use sqlparse::{format, Case, FormatOptions};

let sql = "select id, name from users where active = 1 order by name";
let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };

assert_eq!(
    format(sql, &opts)?,
    "SELECT id,\n       name\nFROM users\nWHERE active = 1\nORDER BY name"
);
# Ok::<(), sqlparse::SqlParseError>(())
```

## What you get

- **`split`**: cut a script into statements. Semicolons inside strings, comments, dollar-quoted bodies and `BEGIN ... END` blocks don't count.
- **`format`**: reindent, aligned layout, keyword and identifier case, comment stripping, operator spacing, string truncation, and Python/PHP string output. Every option from Python is supported.
- **`parse`**: a tree with `Identifier`, `Function`, `Where`, `Case`, `Comparison` and the rest, plus Python's helpers (`get_real_name`, `get_alias`, `get_parameters`, `get_type`, ...).
- **`tokenize`**: the raw token stream.
- **`sqlformat`**: the command-line tool, with the same flags as Python's.

## How it was checked

You can't eyeball "same output as Python", so it was tested four ways:

| Check | Result |
|---|---|
| Upstream's pytest suite, ported to Rust (10 files) | 322 tests: 319 pass, 3 ignored (upstream's own `xfail`s) |
| Extra tests for API upstream doesn't cover, guide examples as doctests | 37 pass |
| Differential test: Python and Rust on the same 4,008 inputs, 19 outputs each | 76,152 comparisons, 0 mismatches |
| Same, on 12,000 fuzzed inputs | 228,000 comparisons, 0 mismatches |

A drift audit against the Python API found one real bug (the CLI decoded `latin-1` as windows-1252) and two API gaps; all three are fixed and tested. The [case study](docs/CASE_STUDY.md) covers the details, including what broke along the way.

## Speed

BENCH_TABLE

Best of 2 interleaved rounds per cell on one Windows laptop; [method and full table](docs/CASE_STUDY.md#performance). Run `python tools/bench/run_all.py` to measure your own machine.

## Install

Not on crates.io yet:

```toml
[dependencies]
sqlparse = { git = "https://github.com/HassanNadeem1122/sqlparse-rs", package = "sqlparse-rs" }
```

```sh
cargo install --git https://github.com/HassanNadeem1122/sqlparse-rs   # sqlformat CLI
sqlformat -r -k upper query.sql
```

Needs Rust 1.82 or newer.

## Docs

- [Guide](docs/GUIDE.md): usage, every format option, custom keywords and rules, the CLI, and a Python-to-Rust mapping table.
- [Case study](docs/CASE_STUDY.md): why this library, how the port was built, how it was verified, benchmarks, and known differences.
- API docs: `cargo doc --open`.

## Differences from Python

Options are typed, so `keyword_case="foo"` is a compile error rather than a runtime one. There is no global mutable lexer: custom keywords go on a `Lexer` you pass to `parse_with` / `format_with`. The library takes `&str`, not file objects. The full list is in the [guide](docs/GUIDE.md#coming-from-python).

## Reproducing the checks

```sh
cargo test                                   # 359 tests + doctests

# Differential test (needs Python with sqlparse 0.6.1 installed)
git clone https://github.com/andialbrecht/sqlparse ../upstream
python tools/diff/corpus.py ../upstream 3000
python tools/diff/py_run.py tools/diff/corpus.json expected.jsonl
cargo run --release --example diff_run -- tools/diff/corpus.json actual.jsonl
python tools/diff/compare.py tools/diff/corpus.json expected.jsonl actual.jsonl

# Benchmarks
python tools/bench/make_inputs.py ../upstream
cargo build --release --example bench
python tools/bench/run_all.py target/release/examples/bench 2
```

## Licence

BSD 3-Clause, the same as python-sqlparse. This is a derivative work: the token rules, keyword tables and test cases come from the Python project. See [LICENSE](LICENSE) and [AUTHORS](AUTHORS).
