# sqlparse-rs

A Rust port of [python-sqlparse](https://github.com/andialbrecht/sqlparse), the SQL splitter, parser and formatter that Django and many other Python tools depend on.

It produces the same tokens, the same parse tree and the same formatted text as Python sqlparse 0.6.1, byte for byte. In the benchmarks below it splits, parses and formats 24x to 43x faster.

```rust
use sqlparse::{format, Case, FormatOptions};

let sql = "select id, name from users where active = 1 order by name";
let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };

assert_eq!(
    format(sql, &opts).unwrap(),
    "SELECT id,\n       name\nFROM users\nWHERE active = 1\nORDER BY name"
);
```

## What you get

- **`split`**: cut a script into statements. Semicolons inside strings, comments, dollar-quoted bodies and `BEGIN ... END` blocks don't count.
- **`format`**: reindent, aligned layout, keyword and identifier case, comment stripping, operator spacing, string truncation, and Python/PHP string output. All of Python's options work except `right_margin`, which Python doesn't implement either.
- **`parse`**: a tree with `Identifier`, `Function`, `Where`, `Case`, `Comparison` and the rest, plus Python's helpers (`get_real_name`, `get_alias`, `get_parameters`, `get_type`, ...).
- **`tokenize`**: the raw token stream.
- **`sqlformat`**: the command-line tool, with the same flags as Python's.

## How it was checked

| Check | Result |
|---|---|
| Upstream's pytest suite, ported to Rust (10 files) | 322 tests: 319 pass, 3 ignored (upstream's own `xfail`s) |
| Tests for API upstream doesn't cover, unit tests, guide examples as doctests | 52 pass |
| Differential test: Python and Rust on the same 4,008 inputs, 19 outputs each | 76,152 comparisons, 0 mismatches |
| Same, on 12,000 fuzzed inputs | 228,000 comparisons, 0 mismatches |

An audit against the Python API also found a CLI bug (`--encoding latin1` decoded as windows-1252) and several missing methods, all fixed and tested. The [case study](docs/CASE_STUDY.md) has the details.

## Speed

| Input | tokenize | split | parse | format | format_reindent |
|---|---:|---:|---:|---:|---:|
| One short query (68 chars) | 69x | 35x | 38x | 34x | 41x |
| Stored procedure (3,065 chars) | 60x | 30x | 40x | 33x | 38x |
| Large SELECT (9,434 chars) | 66x | 27x | 33x | 24x | 30x |
| 500 INSERTs (69,531 chars) | 74x | 34x | 36x | 37x | 43x |
| 400 mixed statements (123,571 chars) | 56x | 31x | 33x | 30x | 40x |

Each figure is Python time divided by Rust time, the median of 5 passes on one Windows laptop. The weakest case measured was 9x (reindenting a list of 1,000 tuples). The [case study](docs/CASE_STUDY.md#performance) explains the method, and [BENCHMARKS.md](docs/BENCHMARKS.md) has every row.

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
cargo test                                   # 371 tests, including doctests

# Differential test (needs Python with sqlparse 0.6.1 installed)
git clone https://github.com/andialbrecht/sqlparse ../upstream
python tools/diff/corpus.py ../upstream 3000
python tools/diff/py_run.py tools/diff/corpus.json expected.jsonl
cargo run --release --example diff_run -- tools/diff/corpus.json actual.jsonl
python tools/diff/compare.py tools/diff/corpus.json expected.jsonl actual.jsonl

# Benchmarks
python tools/bench/make_inputs.py ../upstream
cargo build --release --example bench
python tools/bench/run_all.py target/release/examples/bench > results.json
python tools/bench/report.py results.json
cargo run --release --example probe          # how parse and format scale
```

## Licence

BSD 3-Clause, the same as python-sqlparse. This is a derivative work: the token rules, keyword tables and test cases come from the Python project. See [LICENSE](LICENSE) and [AUTHORS](AUTHORS).
