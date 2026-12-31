# sqlparse-rs

[![CI](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml)
[![Rust 1.82+](https://img.shields.io/badge/rust-1.82%2B-orange)](#install)
[![License: BSD-3-Clause](https://img.shields.io/badge/license-BSD--3--Clause-blue)](LICENSE)

Python's `sqlparse`, rewritten in Rust. It splits SQL scripts into statements, formats queries, and parses them into a tree.

Django uses [python-sqlparse](https://github.com/andialbrecht/sqlparse) to split SQL scripts and print readable queries. In 2026 its author stopped maintaining it, and 0.6.1 was the last release. This is a port of that release. Both versions were run on 18,521 pieces of SQL and no difference turned up in the output. The Rust one was 27 to 56 times faster.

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
  <img alt="Time to reindent 500 INSERT statements. Python sqlparse takes 973 ms and sqlparse-rs takes 28 ms, which is 35 times faster." src="docs/speed-light.svg" width="840">
</picture>

## Install

It isn't on crates.io yet, so point Cargo at the repo.

```toml
[dependencies]
sqlparse-rs = { git = "https://github.com/HassanNadeem1122/sqlparse-rs" }
```

To get the `sqlformat` command:

```sh
cargo install --locked --features cli --git https://github.com/HassanNadeem1122/sqlparse-rs
```

The library needs Rust 1.82 and depends only on the `regex` crates. The command needs Rust 1.88. Python's sqlparse also installs a `sqlformat`, so if you have both, the first one on your `PATH` runs.

The [`sqlparse`](https://crates.io/crates/sqlparse) crate on crates.io is someone else's project from 2022.

## Usage

```rust
use sqlparse_rs::{format, Case, FormatOptions};

let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
let out = format("select a, b from t where x = 1", &opts).unwrap();

assert_eq!(out, "SELECT a,\n       b\nFROM t\nWHERE x = 1");
```

`split` ignores semicolons inside strings, comments, dollar-quoted bodies and `BEGIN ... END` blocks.

```rust
let statements = sqlparse_rs::split("select 'a;b'; select 2");

assert_eq!(statements, ["select 'a;b';", "select 2"]);
```

`parse` returns the same tree as Python, with the same helper names (`get_real_name`, `get_alias`, `token_next_by`).

```rust
let statements = sqlparse_rs::parse("select * from foo").unwrap();

assert_eq!(statements[0].get_type(), "SELECT");
```

There is also `tokenize` if you only want the tokens. Every formatting option from Python works except `right_margin`, which was never implemented there either. The [guide](docs/GUIDE.md) lists them all and has a table for moving Python code over.

## Python

The [`python`](python/) folder has bindings for `parse`, `split` and `format`.

```python
import sqlparse_rust

sqlparse_rust.split("select 1; select 2")
sqlparse_rust.format("select a from t", reindent=True, keyword_case="upper")
```

They take the same arguments and raise the same errors as the originals. Splitting and formatting from Python was 26 to 40 times faster than sqlparse on ordinary input.

Django can run on them. Add `"sqlparse_rust.django"` to `INSTALLED_APPS` and Django's calls to sqlparse go to Rust. Django 5.2's own test suite passes that way on SQLite, PostgreSQL and MySQL. So do the tests of seven tools that use sqlparse, such as pgcli, mycli and sqllineage. It won't make pages load faster, because Django only uses sqlparse for migrations, table inspection and the `--debug-sql` option of its test runner.

You have to build the package from source for now, and [its README](python/README.md) explains how.

## Is this the right tool?

sqlparse doesn't check whether your SQL is valid. That makes it good for splitting scripts, tidying queries for logs, and handling SQL that a strict parser would reject.

If you need a typed syntax tree or errors on bad SQL, use [sqlparser-rs](https://github.com/apache/datafusion-sqlparser-rs). To translate between dialects, use [sqlglot](https://github.com/tobymao/sqlglot). For linting there are [sqlfluff](https://github.com/sqlfluff/sqlfluff) and [sqruff](https://github.com/quarylabs/sqruff).

## Speed

How many times faster than Python 3.12, by input:

| Input | tokenize | split | parse | format | reindent |
|---|---:|---:|---:|---:|---:|
| One short query (68 chars) | 52x | 36x | 39x | 33x | 38x |
| Stored procedure (3,065 chars) | 51x | 36x | 43x | 32x | 41x |
| Large SELECT (9,434 chars) | 51x | 28x | 33x | 28x | 30x |
| 500 INSERTs (69,531 chars) | 54x | 34x | 35x | 38x | 35x |
| 400 mixed statements (123,571 chars) | 49x | 32x | 27x | 35x | 30x |
| 4,000 INSERTs (563,173 chars) | 54x | 41x | 49x | 38x | 56x |

These are for Rust code calling the library, and are medians of 5 runs on one Windows laptop. The worst case found was 9x, for reindenting a list of 1,000 tuples. [BENCHMARKS.md](docs/BENCHMARKS.md) has every row and its spread.

Long `IN` lists are a [known slow case](https://github.com/andialbrecht/sqlparse/issues/621) in sqlparse. With 2,000 ids, parsing took 90 ms there and 3 ms with the Rust package called from Python. Both are medians of nine runs, taken in turns on Linux on the same laptop.

## Tests

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/compared-dark.svg">
  <img alt="18,521 inputs run through Python and Rust, compared 34 ways each. 0 differences in 629,714 comparisons." src="docs/compared-light.svg" width="840">
</picture>

317 of upstream's 325 tests were ported and pass. Another two are ported and ignored, because upstream marks them as expected failures. This repo adds 98 of its own.

The main check runs Python and Rust on the same SQL and compares the tokens, the tree, the split and 30 kinds of formatting. That came to 629,714 comparisons with no differences, on generated queries, random strings and 2,513 real files from sqlfluff. It doesn't prove there are none. [TESTING.md](docs/TESTING.md) has the counts and the commands to run it yourself.

## How it was built

An AI agent, [Claude Code](https://claude.com/claude-code), wrote the code and the tests in December 2026. That's why there is so much testing, and why CI compares against Python on every push. The [case study](docs/CASE_STUDY.md) covers how it went, including the bugs that got through the first time and a benchmark that had to be redone.

## Contributing

If some SQL comes out differently here than in Python, please [open an issue](https://github.com/HassanNadeem1122/sqlparse-rs/issues/new/choose). [CONTRIBUTING.md](CONTRIBUTING.md) has the rest.

## License

BSD 3-Clause, same as python-sqlparse. The token rules, keyword tables and test cases come from that project. See [LICENSE](LICENSE) and [AUTHORS](AUTHORS).
