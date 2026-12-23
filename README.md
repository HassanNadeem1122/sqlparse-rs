# sqlparse-rs

**Split, format and parse SQL in Rust, with the behaviour of Python's `sqlparse`.**

[![CI](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml)
[![Rust 1.82+](https://img.shields.io/badge/rust-1.82%2B-orange)](#install)
[![License: BSD-3-Clause](https://img.shields.io/badge/license-BSD--3--Clause-blue)](LICENSE)

[Install](#install) · [Use it](#use-it) · [Speed](#speed) · [How it was checked](#how-it-was-checked) · [Guide](docs/GUIDE.md) · [Case study](docs/CASE_STUDY.md)

Django uses [python-sqlparse](https://github.com/andialbrecht/sqlparse) to split SQL scripts and print readable queries. In 2026 its author ended maintenance and made 0.6.1 the final release.

sqlparse-rs is that release rebuilt in Rust: a library, a `sqlformat` command and [Python bindings](#from-python). The Rust library gives the same tokens, the same parse tree and the same formatted text as the original on all 18,521 inputs tested (629,714 comparisons, 0 differences), and runs 27x to 56x faster in the [benchmarks](#speed).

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

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/speed-dark.svg">
  <img alt="Time to reindent 500 INSERT statements: Python sqlparse 973 ms, sqlparse-rs 28 ms, 35 times faster." src="docs/speed-light.svg" width="700">
</picture>

## Install

The library, in `Cargo.toml` (it is not on crates.io yet):

```toml
[dependencies]
sqlparse-rs = { git = "https://github.com/HassanNadeem1122/sqlparse-rs" }
```

The `sqlformat` command:

```sh
cargo install --locked --features cli --git https://github.com/HassanNadeem1122/sqlparse-rs
sqlformat -r -k upper query.sql
```

The library depends only on the `regex` crates and builds on Rust 1.82. The CLI is behind the `cli` feature, which adds `encoding_rs` and needs Rust 1.88. Python's sqlparse installs a script with the same name, `sqlformat`, so whichever comes first on your `PATH` wins.

The `sqlparse` name on crates.io belongs to [an unrelated crate](https://crates.io/crates/sqlparse) from 2022. This project shares no code with it.

## Use it

Format:

```rust
use sqlparse_rs::{format, Case, FormatOptions};

let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
let out = format("select a, b from t where x = 1", &opts).unwrap();

assert_eq!(out, "SELECT a,\n       b\nFROM t\nWHERE x = 1");
```

Split a script into statements. Semicolons inside strings, comments and procedure bodies don't count:

```rust
let statements = sqlparse_rs::split("select 'a;b'; select 2");

assert_eq!(statements, ["select 'a;b';", "select 2"]);
```

Parse, and ask questions about the tree:

```rust
let statements = sqlparse_rs::parse("select * from foo").unwrap();

assert_eq!(statements[0].get_type(), "SELECT");
```

The [guide](docs/GUIDE.md) covers every option, custom keywords and the command line.

## From Python

[`python/`](python/) holds Python bindings for `split` and `format`, built with PyO3 and maturin. The package is called `sqlparse-rust`, because another project already uses the name `sqlparse-rs` on PyPI.

```python
import sqlparse_rust

sqlparse_rust.split("select 1; select 2")             # ['select 1;', 'select 2']
sqlparse_rust.format("select a from t", reindent=True, keyword_case="upper")
```

Both take the arguments of `sqlparse.split` and `sqlparse.format`, and invalid options raise `SQLParseError` with Python's messages. A test that calls both libraries in one process found 0 differences in 854,352 comparisons, counting which calls raise.

`parse()` is not bound, so code that walks the token tree still needs python-sqlparse. Django is one such case. The package is not on PyPI, and its speed has not been measured yet; the table above times Rust called from Rust and does not apply to Python callers. The [bindings README](python/README.md) lists what is covered, the known differences and how to build the wheel.

## What you get

- **`split`**: cut a script into statements. Semicolons inside strings, comments, dollar-quoted bodies and `BEGIN ... END` blocks don't count.
- **`format`**: reindent, aligned layout, keyword and identifier case, comment stripping, operator spacing, string truncation, and Python/PHP string output. All of Python's options work except `right_margin`, which Python doesn't implement either.
- **`parse`**: a tree with `Identifier`, `Function`, `Where`, `Case`, `Comparison` and the rest, plus Python's helpers (`get_real_name`, `get_alias`, `get_parameters`, `get_type`, ...).
- **`tokenize`**: the raw token stream.
- **`sqlformat`**: the command-line tool, with the same flags as Python's.

Method names follow Python's (`get_real_name`, `token_next_by`, `match_`) so that code and habits carry over. That is a choice, and a Rust-first API would look different.

## When to use something else

sqlparse-rs does not check that SQL is valid, and it knows no dialect in depth. It reads what it is given and keeps every character it does not understand. That suits splitting scripts, tidying queries for logs, and SQL that a strict parser would reject. For other jobs:

- **Reject invalid SQL, or get a typed syntax tree in Rust:** [sqlparser-rs](https://github.com/apache/datafusion-sqlparser-rs).
- **Translate between dialects:** [sqlglot](https://github.com/tobymao/sqlglot) (Python).
- **Lint SQL against style rules:** [sqlfluff](https://github.com/sqlfluff/sqlfluff) or [sqruff](https://github.com/quarylabs/sqruff).
- **Walk the token tree from Python:** python-sqlparse itself. The bindings here have no `parse()`.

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

## How it was checked

| Check | Result |
|---|---|
| Upstream's pytest suite, ported to Rust | 319 of its 325 test functions ported: 317 pass, 2 ignored (upstream's own `xfail`s) |
| Tests written for this port: API upstream doesn't cover, invariants on random input, unit tests, doctests | 97 pass |
| Differential test on generated SQL and upstream's own test strings (4,008 inputs) | 136,272 comparisons, 0 differences |
| Differential test on random strings (12,000 inputs) | 408,000 comparisons, 0 differences |
| Differential test on real SQL: sqlfluff's fixtures for 28 dialects (2,513 files) | 85,442 comparisons, 0 differences |

A comparison is one output checked for equality with Python's. There are 34 per input: tokens, split result, tree, names, and `format` under each of 30 option combinations. The claim is "no difference found", which is weaker than "none exists": [limits](docs/CASE_STUDY.md#limits-of-this-evidence).

## How it was built

This port was written in December 2026 with [Claude Code](https://claude.com/claude-code), an AI coding agent, working to a brief: port a widely used library (about 4,400 lines, 8,200 with its tests), prove the result instead of asserting it, and report numbers as measured. The agent wrote the code and the tests. The commit history shows that.

So don't take the code on trust. Every count on this page comes from a command in this repository, and CI reruns the tests and a comparison against Python on every push. The [case study](docs/CASE_STUDY.md) records what the checks caught, including bugs found after the first published version and a benchmark that had to be redone.

## Differences from Python

Options are typed, so `keyword_case="foo"` is a compile error where Python raises at runtime. There is no global mutable lexer: custom keywords go on a `Lexer` you pass to `parse_with` / `format_with`. The library takes `&str`, not file objects. `sqlformat --version` prints this crate's version, not 0.6.1. The full list is in the [guide](docs/GUIDE.md#coming-from-python).

## Docs

- [Guide](docs/GUIDE.md): usage, every format option, custom keywords and rules, the CLI, and a Python-to-Rust mapping table.
- [Case study](docs/CASE_STUDY.md): why this library, how the port was built and verified, what went wrong, benchmarks, and limits.
- API docs: `cargo doc --open`.

## Reproducing the checks

These are POSIX shell commands. On Windows, run them in Git Bash and use `bench.exe` where they say `bench`.

```sh
cargo test --all-features                    # 414 tests, including doctests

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
python tools/bench/chart.py                  # the chart at the top, from docs/bench_results.json
cargo run --release --example probe          # how parse and format scale
python tools/bench/peak_memory.py target/release/examples/bench dump_4000 format
```

The Python bindings have their own tests and benchmark: see [python/README.md](python/README.md#reproducing-the-checks).

## Contributing and contact

Found SQL that comes out differently here and in Python? [Open an issue](https://github.com/HassanNadeem1122/sqlparse-rs/issues/new/choose): that is the most useful report there is. [CONTRIBUTING.md](CONTRIBUTING.md) says what fits the project, and [SECURITY.md](SECURITY.md) how to report a vulnerability.

For anything else, write to Hassan Nadeem at [hassannadeem0103@gmail.com](mailto:hassannadeem0103@gmail.com).

## Licence

BSD 3-Clause, the same as python-sqlparse. This is a derivative work: the token rules, keyword tables and test cases come from the Python project. See [LICENSE](LICENSE) and [AUTHORS](AUTHORS).
