# sqlparse-rs

[![CI](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/HassanNadeem1122/sqlparse-rs/actions/workflows/ci.yml)
[![Rust 1.82+](https://img.shields.io/badge/rust-1.82%2B-orange)](#install)
[![License: BSD-3-Clause](https://img.shields.io/badge/license-BSD--3--Clause-blue)](LICENSE)

[Guide](docs/GUIDE.md) | [Use it from Python](python/README.md) | [Benchmarks](docs/BENCHMARKS.md) | [Testing](docs/TESTING.md) | [Changelog](CHANGELOG.md)

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/speed-still.png">
  <img src="docs/speed.gif" alt="973 squares fill up, one for each millisecond. Rust is done after 28 of them and Python needs all 973." width="100%">
</picture>

Each square is a millisecond, and the picture runs at real speed. Both are formatting the same 500 `INSERT` statements.

## What is sqlparse-rs?

It's Python's [sqlparse](https://github.com/andialbrecht/sqlparse), rewritten in Rust. It splits SQL scripts into statements, formats queries and parses them into a tree.

Django uses sqlparse, and in 2026 its author stopped maintaining it. I ported the last release, 0.6.1, and ran both on 18,521 pieces of SQL without finding a difference in the output.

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

## Why use it

- **It gives the same result as Python.** Names, options and even the odd corners match, so you can move code over without rewriting it.
- **It's a lot faster.** The [numbers](#speed) are further down.
- **It doesn't mind broken SQL.** Half a query, a typo or a dialect it doesn't know is fine.
- **It has no unsafe code.** The library forbids it, and depends only on the regex crates.

## Install

It isn't on crates.io yet, so point Cargo at the repo.

```toml
[dependencies]
sqlparse-rs = { git = "https://github.com/HassanNadeem1122/sqlparse-rs" }
```

For the `sqlformat` command, which needs Rust 1.88:

```sh
cargo install --locked --features cli --git https://github.com/HassanNadeem1122/sqlparse-rs
```

The [`sqlparse`](https://crates.io/crates/sqlparse) crate on crates.io is a different project.

## Usage

Format a query:

```rust
use sqlparse_rs::{format, Case, FormatOptions};

let opts = FormatOptions { reindent: true, keyword_case: Some(Case::Upper), ..Default::default() };
let out = format("select a, b from t where x = 1", &opts).unwrap();

assert_eq!(out, "SELECT a,\n       b\nFROM t\nWHERE x = 1");
```

Split a script. Semicolons inside strings, comments and `BEGIN ... END` blocks are left alone.

```rust
let statements = sqlparse_rs::split("select 'a;b'; select 2");

assert_eq!(statements, ["select 'a;b';", "select 2"]);
```

Parse a statement:

```rust
let statements = sqlparse_rs::parse("select * from foo").unwrap();

assert_eq!(statements[0].get_type(), "SELECT");
```

Names and options are the same as in Python. If you're moving code over, the [guide](docs/GUIDE.md#coming-from-python) has a table for that.

## Python and Django

The [`python`](python/README.md) folder has a package with the same `split`, `format` and `parse`. You build it from source for now.

```python
import sqlparse_rust

sqlparse_rust.format("select a from t", reindent=True, keyword_case="upper")
```

Add `"sqlparse_rust.django"` to `INSTALLED_APPS` and Django uses it too. Django 5.2's own tests pass that way on SQLite, PostgreSQL and MySQL. Your pages won't load faster, because Django only needs sqlparse for things like migrations.

## Speed

On ordinary input the Rust library was 27 to 56 times faster than Python 3.12 on my laptop. The worst case I found was 9 times, for a list of 1,000 tuples, and that case is about twice as fast now. On a Linux server it was 29 to 51 times faster, and 19 at worst. Calling it from Python was 26 to 40 times faster. [BENCHMARKS.md](docs/BENCHMARKS.md) has all the numbers.

## Requirements

| | |
|---|---|
| The library | Rust 1.82 or newer |
| The `sqlformat` command | Rust 1.88 or newer |
| The Python package | Python 3.10 or newer, and Rust 1.85 or newer to build it |
| Systems | CI runs on Linux, Windows and macOS |

## When to use something else

sqlparse never checks if your SQL is valid. That's handy for splitting scripts or tidying up logs, but if you need errors on bad SQL, use [sqlparser-rs](https://github.com/apache/datafusion-sqlparser-rs). [sqlglot](https://github.com/tobymao/sqlglot) translates between dialects, and [sqlfluff](https://github.com/sqlfluff/sqlfluff) and [sqruff](https://github.com/quarylabs/sqruff) are linters.

## How it was built

[Claude Code](https://claude.com/claude-code) wrote the code and the tests, so every push is compared against the Python version. [TESTING.md](docs/TESTING.md) explains the checks, and the [case study](docs/CASE_STUDY.md) covers what went wrong on the way.

## Documentation

| | |
|---|---|
| [Guide](docs/GUIDE.md) | Splitting, formatting and parsing with examples, and a table for people coming from Python |
| [Python package](python/README.md) | Installing it, using it in Django, and what it does differently |
| [Testing](docs/TESTING.md) | What is compared with Python, and how to run it yourself |
| [Benchmarks](docs/BENCHMARKS.md) | All the numbers and how they were measured |
| [Case study](docs/CASE_STUDY.md) | How the port was made and the bugs found on the way |

## Contributing

If some SQL comes out differently than in Python, please [open an issue](https://github.com/HassanNadeem1122/sqlparse-rs/issues/new/choose). Setup is in [CONTRIBUTING.md](CONTRIBUTING.md), and everyone follows the [code of conduct](CODE_OF_CONDUCT.md).

If some SQL crashes it or makes it hang, don't open an issue. [SECURITY.md](SECURITY.md) says where to write.

## License

BSD 3-Clause, the same as python-sqlparse. The token rules, keyword tables and test cases come from there. See [LICENSE](LICENSE), [NOTICE](NOTICE) and [AUTHORS](AUTHORS).
