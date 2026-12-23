# sqlparse-rs

[![CI](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml)
[![License: BSD-3-Clause](https://img.shields.io/badge/license-BSD--3--Clause-blue)](LICENSE)

A Rust port of [python-sqlparse](https://github.com/andialbrecht/sqlparse), the SQL splitter, parser and formatter that Django depends on.

Its author ended maintenance in 2026 and made 0.6.1 the final release. This port reproduces that release: the same tokens, the same parse tree and the same formatted text, checked against the Python original on 18,521 inputs (629,714 comparisons, 0 differences). It splits, parses and formats 27x to 56x faster in the benchmarks below.

```console
$ cat query.sql
select id, name, email from users u join orders o on o.user_id = u.id where o.total > 100 and u.active = 1 order by name

$ sqlformat -r -k upper query.sql
SELECT id,
       name,
       email
FROM users u
JOIN orders o ON o.user_id = u.id
WHERE o.total > 100
  AND u.active = 1
ORDER BY name
```

The same thing from Rust:

```rust
use sqlparse_rs::{format, Case, FormatOptions};

let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
let out = format("select a, b from t where x = 1", &opts).unwrap();

assert_eq!(out, "SELECT a,\n       b\nFROM t\nWHERE x = 1");
```

## What you get

- **`split`**: cut a script into statements. Semicolons inside strings, comments, dollar-quoted bodies and `BEGIN ... END` blocks don't count.
- **`format`**: reindent, aligned layout, keyword and identifier case, comment stripping, operator spacing, string truncation, and Python/PHP string output. All of Python's options work except `right_margin`, which Python doesn't implement either.
- **`parse`**: a tree with `Identifier`, `Function`, `Where`, `Case`, `Comparison` and the rest, plus Python's helpers (`get_real_name`, `get_alias`, `get_parameters`, `get_type`, ...).
- **`tokenize`**: the raw token stream.
- **`sqlformat`**: the command-line tool, with the same flags as Python's.

Method names follow Python's (`get_real_name`, `token_next_by`, `match_`) so that code and habits carry over. That is a choice, and a Rust-first API would look different.

## How it was built

This port was written in December 2026 with [Claude Code](https://claude.com/claude-code), an AI coding agent, working to a brief: port a widely used library (about 4,400 lines, 8,200 with its tests), prove the result instead of asserting it, and report numbers as measured. The agent wrote the code and the tests. The commit history shows that.

So don't take the code on trust. Every count on this page comes from a command in this repository, and CI reruns the tests and a comparison against Python on every push. The [case study](docs/CASE_STUDY.md) records what the checks caught, including bugs found after the first published version and a benchmark that had to be redone.

## How it was checked

| Check | Result |
|---|---|
| Upstream's pytest suite, ported to Rust | 319 of its 325 test functions ported: 317 pass, 2 ignored (upstream's own `xfail`s) |
| Tests written for this port: API upstream doesn't cover, invariants on random input, unit tests, doctests | 95 pass |
| Differential test on generated SQL and upstream's own test strings (4,008 inputs) | 136,272 comparisons, 0 differences |
| Differential test on random strings (12,000 inputs) | 408,000 comparisons, 0 differences |
| Differential test on real SQL: sqlfluff's fixtures for 28 dialects (2,513 files) | 85,442 comparisons, 0 differences |

A comparison is one output checked for equality with Python's. There are 34 per input: tokens, split result, tree, names, and `format` under each of 30 option combinations. The claim is "no difference found", which is weaker than "none exists": [limits](docs/CASE_STUDY.md#limits-of-this-evidence).

## Speed

| Input | tokenize | split | parse | format | format_reindent |
|---|---:|---:|---:|---:|---:|
| One short query (68 chars) | 52x | 36x | 39x | 33x | 38x |
| Stored procedure (3,065 chars) | 51x | 36x | 43x | 32x | 41x |
| Large SELECT (9,434 chars) | 51x | 28x | 33x | 28x | 30x |
| 500 INSERTs (69,531 chars) | 54x | 34x | 35x | 38x | 35x |
| 400 mixed statements (123,571 chars) | 49x | 32x | 27x | 35x | 30x |
| 4,000 INSERTs (563,173 chars) | 54x | 41x | 49x | 38x | 56x |

Each figure is Python time divided by Rust time: the median of 5 paired passes on one Windows laptop. The weakest case measured was 9x (reindenting a list of 1,000 tuples). The [case study](docs/CASE_STUDY.md#performance) explains the method, and [BENCHMARKS.md](docs/BENCHMARKS.md) has every row with its spread.

## Install

Not on crates.io yet:

```toml
[dependencies]
sqlparse-rs = { git = "https://github.com/HassanNadeem1122/sqlparse-rs" }
```

```sh
cargo install --locked --features cli --git https://github.com/HassanNadeem1122/sqlparse-rs   # sqlformat CLI
sqlformat -r -k upper query.sql
```

The library depends only on the `regex` crates and builds on Rust 1.82. The CLI is behind the `cli` feature, which adds `encoding_rs` and needs Rust 1.88. Python's sqlparse installs a script with the same name, `sqlformat`, so whichever comes first on your `PATH` wins.

The `sqlparse` name on crates.io belongs to [an unrelated crate](https://crates.io/crates/sqlparse) from 2022. This project shares no code with it.

## From Python

[`python/`](python/) holds Python bindings for `split` and `format`, built with PyO3 and maturin. The package is called `sqlparse-rust`, because another project already uses the name `sqlparse-rs` on PyPI.

```python
import sqlparse_rust

sqlparse_rust.split("select 1; select 2")             # ['select 1;', 'select 2']
sqlparse_rust.format("select a from t", reindent=True, keyword_case="upper")
```

Both take the arguments of `sqlparse.split` and `sqlparse.format`, and invalid options raise `SQLParseError` with Python's messages. A test that calls both libraries in one process found 0 differences in 598,352 comparisons, counting which calls raise.

`parse()` is not bound, so code that walks the token tree still needs python-sqlparse. Django is one such case. The package is not on PyPI, and its speed has not been measured yet; the table above times Rust called from Rust and does not apply to Python callers. The [bindings README](python/README.md) lists what is covered, the known differences and how to build the wheel.

## Docs

- [Guide](docs/GUIDE.md): usage, every format option, custom keywords and rules, the CLI, and a Python-to-Rust mapping table.
- [Case study](docs/CASE_STUDY.md): why this library, how the port was built and verified, what went wrong, benchmarks, and limits.
- API docs: `cargo doc --open`.

## Differences from Python

Options are typed, so `keyword_case="foo"` is a compile error where Python raises at runtime. There is no global mutable lexer: custom keywords go on a `Lexer` you pass to `parse_with` / `format_with`. The library takes `&str`, not file objects. `sqlformat --version` prints this crate's version, not 0.6.1. The full list is in the [guide](docs/GUIDE.md#coming-from-python).

## Reproducing the checks

These are POSIX shell commands. On Windows, run them in Git Bash and use `bench.exe` where they say `bench`.

```sh
cargo test --all-features                    # 412 tests, including doctests

# Differential test: needs Python 3.12 and the upstream commit the port targets
git clone https://github.com/andialbrecht/sqlparse ../upstream
git -C ../upstream checkout 7d5bbe37a381913c2e86c135833ce4329c642cd0
export PYTHONPATH=../upstream                 # pure Python, no install needed

python tools/diff/corpus.py ../upstream 3000                 # writes tools/diff/corpus.json
python tools/diff/fuzz_corpus.py fuzz.json 12000 7           # 12,000 random strings, seed 7
for corpus in tools/diff/corpus.json fuzz.json; do
  python tools/diff/py_run.py $corpus expected.jsonl
  cargo run --release --example diff_run -- $corpus actual.jsonl
  python tools/diff/compare.py $corpus expected.jsonl actual.jsonl
done
# Repeat the loop with SQLPARSE_DIFF_OPTIONS=tools/diff/options2.json for the
# second set of 15 option combinations. tools/diff/dir_corpus.py builds a
# corpus from any folder of .sql files (its header shows the sqlfluff commands).

# Benchmarks
python tools/bench/make_inputs.py ../upstream
cargo build --release --example bench
python tools/bench/run_all.py target/release/examples/bench > results.json
python tools/bench/report.py results.json
cargo run --release --example probe          # how parse and format scale
python tools/bench/peak_memory.py target/release/examples/bench dump_4000 format
```

The Python bindings have their own tests and benchmark: see [python/README.md](python/README.md#reproducing-the-checks).

## Licence

BSD 3-Clause, the same as python-sqlparse. This is a derivative work: the token rules, keyword tables and test cases come from the Python project. See [LICENSE](LICENSE) and [AUTHORS](AUTHORS).
