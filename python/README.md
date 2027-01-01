# sqlparse-rust

`parse`, `split` and `format` from [python-sqlparse](https://github.com/andialbrecht/sqlparse) 0.6.1, running in Rust. Django can run on it. It uses [sqlparse-rs](https://github.com/HassanNadeem1122/sqlparse-rs), a port of that library.

```python
import sqlparse_rust

sqlparse_rust.split("select 1; select 2")
# ['select 1;', 'select 2']

print(sqlparse_rust.format("select a, b from t where x = 1", reindent=True, keyword_case="upper"))
# SELECT a,
#        b
# FROM t
# WHERE x = 1
```

Both libraries were compared 892,858 times without a difference turning up. On ordinary input this one split and formatted 26 to 40 times faster. Read the [differences](#differences-from-python-sqlparse) before you switch.

## In Django

Add one line to your settings:

```python
INSTALLED_APPS = [
    ...
    "sqlparse_rust.django",
]
```

Django calls sqlparse when it reads constraints from SQLite and MySQL tables, runs a `RunSQL` script, or prints a failed test's queries for `--debug-sql`. With this app those calls run in Rust. Nothing else in the project changes, and taking the line out puts Python's version back.

Django's own test suite passes on it with SQLite, PostgreSQL and MySQL. That is about 18,200 tests on each, from Django 5.2.20.

Don't expect your site to feel faster. Django only calls sqlparse in the places above, and an ordinary page doesn't touch it. The reason to switch is that python-sqlparse [has ended](https://github.com/andialbrecht/sqlparse/discussions/945) and Django depends on it. This is one way to keep going with the same behaviour.

## In other Python code

Any code that says `import sqlparse` can use it too. Run this once at startup:

```python
import sqlparse_rust

sqlparse_rust.install_as_sqlparse()
```

It replaces `sqlparse.parse`, `parsestream`, `format` and `split`, and `uninstall_as_sqlparse()` puts them back. A module that ran `from sqlparse import parse` earlier keeps the Python function.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/HassanNadeem1122/sqlparse-rs/main/docs/speed-python-dark.svg">
  <img alt="Reindenting 500 INSERT statements from Python. Python sqlparse takes 854 ms and sqlparse-rust takes 24 ms, which is 36 times faster." src="https://raw.githubusercontent.com/HassanNadeem1122/sqlparse-rs/main/docs/speed-python-light.svg" width="840">
</picture>

## Install

It isn't on PyPI yet, so you build it. You need Python 3.10, Rust 1.85 and [maturin](https://www.maturin.rs), or anything newer.

```sh
git clone https://github.com/HassanNadeem1122/sqlparse-rs
cd sqlparse-rs/python
pip install maturin
maturin build --release --locked --out dist
pip install --no-index --find-links dist sqlparse-rust
```

`parse` and the Django app also need `sqlparse==0.6.1`. Django installs sqlparse itself, but check the version. With any other one the app stops at startup and says so.

If you use Rust's GNU toolchain on Windows, the build may stop with `error calling dlltool`. Linking against Python's own import library gets past it:

```sh
export PYO3_USE_RAW_DYLIB=0
export RUSTFLAGS='-L native=C:\path\to\Python312\libs'
maturin build --release --locked --out dist
```

## What works

`parse(sql, encoding=None)` returns a tuple of statements and `parsestream` yields them. They are python-sqlparse's own classes, such as `sqlparse.sql.Identifier`, so every method works on them and so do `isinstance` checks. Rust finds the tokens and groups them, and then builds the Python objects.

`split(sql, encoding=None, strip_semicolon=False)` returns a list of strings. `format(sql, encoding=None, **options)` returns a string and takes every option sqlparse 0.6.1 does, with the same defaults.

You can pass a `str`, `bytes` or an open text file. Bytes are decoded with `encoding`, or as UTF-8 if you don't give one. If they aren't valid UTF-8 it falls back to `unicode-escape`, like Python does.

Options are checked in the same order as in Python, and a bad one raises `sqlparse_rust.SQLParseError` with the same message. Python is loose in places and this copies it. For example `strip_comments=1` is fine but `strip_comments=None` is an error, and options it doesn't know are ignored. `right_margin` raises `NotImplementedError`, as it does in Python.

Other Python threads keep running while Rust works, because the GIL is released. `parse` takes it back to build the Python objects.

## What's missing

The `sql`, `tokens`, `lexer`, `filters` and `engine` modules aren't here. `parse` borrows the first two from python-sqlparse, so that package has to stay installed. Code that builds its own `FilterStack` keeps running in Python.

## Differences from python-sqlparse

- A string with half a surrogate pair, such as `"\ud800"`, raises `UnicodeEncodeError`. Rust strings can't hold one. After `install_as_sqlparse()` such a string goes to Python instead, but one inside an open file still raises.
- If you change Python's shared lexer, its keyword tables or its grouping limits, the functions in `sqlparse_rust` won't notice. The ones that `install_as_sqlparse()` puts in place do, and hand the work back to Python.
- `sqlparse_rust.SQLParseError` is its own class. After `install_as_sqlparse()` you get `sqlparse.exceptions.SQLParseError`, as before.
- A few letters change case here but not in older Pythons, because Rust has newer Unicode tables. `ɤ` is one that Python 3.12 leaves alone.
- With hundreds of nested `BEGIN` blocks, Python's error message depends on how deep your own call stack is. This package always gives the same one. The exception type is `SQLParseError` in both.
- Integer options are capped at 2,147,483,647. No test found a case where that matters.
- Running out of memory should kill the process instead of raising `MemoryError`. That comes from Rust and wasn't tested.

## Tests

Each comparison makes the same call to both libraries and expects the same result, or the same exception and message.

| Input | Comparisons | Differences |
|---|---:|---:|
| Generated SQL and upstream's test strings (4,008) | 128,256 | 0 |
| Random strings (20,000) | 640,000 | 0 |
| Real SQL files from sqlfluff (2,513) | 80,416 | 0 |
| Option values, input types and errors | 5,680 | 0 |
| Whole trees from `parse`, on SQL like the above (38,506) | 38,506 | 0 |

A tree comparison checks the class of every node, all of its attributes, its children and which node its parent link points at.

These ran on Python 3.12 on Windows. CI repeats a smaller set on Linux and on an Intel Mac. On Linux it also runs the last two rows on Python 3.10 and 3.14. Macs with Apple chips, PyPy and free-threaded Python haven't been tried.

### With Django

Every one of Django 5.2.20's own tests was run with the Rust functions in place.

| Database | Tests run | Failed |
|---|---:|---:|
| SQLite | 18,205 | 0 |
| PostgreSQL 17 | 18,205 | 0 |
| MySQL 8.4 | 18,207 | 0 |

Python's engine was switched off in these runs, so a call that didn't reach Rust would have failed its test. Django skips some tests on each database, as it always does.

### With tools that use sqlparse

These are the tools' own tests, run on Python and then on Rust. Every test had the same result on both.

| Tool | Tests that pass | Calls answered by Rust |
|---|---:|---:|
| [pgcli](https://github.com/dbcli/pgcli) 4.8.1 | 2,685 | 9,737 |
| [sqllineage](https://github.com/reata/sqllineage) 1.5.10 | 923 | 3,036 |
| [mycli](https://github.com/dbcli/mycli) 2.36.0 | 5,170 | about 2,600 |
| [litecli](https://github.com/dbcli/litecli) 1.17.1 | 228 | 476 |
| [django-silk](https://github.com/jazzband/django-silk) 5.6.0 | 271 | about 160 |
| [dbt-core](https://github.com/dbt-labs/dbt-core) 1.12.8, unit tests | 2,109 | 8 |
| [django-debug-toolbar](https://github.com/django-commons/django-debug-toolbar) 9.0.0 | 350 | 1 |

The last two say little. Their tests hardly touch sqlparse, and the toolbar builds its own `FilterStack`, which stays in Python. Where it says about, the number changes from run to run on Python as well.

python-sqlparse's own 537 tests pass too.

### Trying to break it

[stress.py](https://github.com/HassanNadeem1122/sqlparse-rs/blob/main/python/tests/stress.py) sends 53 awkward shapes of SQL, up to 100,000 repeats each, through a thread with a 128 KiB stack. All 795 calls come back with a result or an exception. The first run didn't. About a thousand nested `BEGIN` blocks crashed the whole process, and that is fixed.

It also makes the same calls 12,000 times and watches the memory, which stays level. Eight threads working at once for 20 seconds gave 33,533 rounds of answers with none wrong.

A [workflow](https://github.com/HassanNadeem1122/sqlparse-rs/blob/main/.github/workflows/tools.yml) runs all of this again when the code changes.

## Speed

How many times faster than python-sqlparse, both called from Python 3.12:

| Input | split | format | reindent |
|---|---:|---:|---:|
| One short query (68 chars) | 30x | 30x | 35x |
| Stored procedure (3,065 chars) | 28x | 27x | 35x |
| Large SELECT (9,434 chars) | 26x | 27x | 26x |
| 500 INSERTs (69,531 chars) | 33x | 40x | 36x |
| 400 mixed statements (123,571 chars) | 32x | 32x | 29x |
| 4,000 INSERTs (563,173 chars) | 34x | 30x | 37x |

These are medians of 5 runs on one Windows laptop on mains power. The laptop was doing a little other work at the time, and some single runs were far off. The lowest was 9x, for formatting the 4,000 INSERTs.

Going through Python costs about 11% on inputs like these, compared with calling the Rust library directly in the same runs. `parse` isn't in the table. In a rough check on three inputs it was 17 to 20 times faster than Python's, which is less because it has to build the Python objects. The hostile inputs from upstream's tests ranged from 9x to 200x. [results.json](https://github.com/HassanNadeem1122/sqlparse-rs/blob/main/python/bench/results.json) has every sample.

## Running the tests

Install the package, get a copy of upstream as described in [TESTING.md](https://github.com/HassanNadeem1122/sqlparse-rs/blob/main/docs/TESTING.md#comparing-with-python), then run these from the top of the repo.

```sh
export PYTHONPATH=../upstream
python -m unittest discover -s python/tests

python tools/diff/corpus.py ../upstream 3000
python tools/diff/fuzz_corpus.py fuzz.json 12000 7
python tools/diff/fuzz_corpus.py fuzz2026.json 8000 2026
python python/tests/differential.py tools/diff/corpus.json fuzz.json fuzz2026.json
```

To run python-sqlparse's tests and Django's on the Rust functions:

```sh
pip install django==5.2.20 pytest
PYTHONPATH=../upstream:python/tests python -m pytest -p upstream_plugin ../upstream/tests

git clone --depth 1 --branch 5.2.20 https://github.com/django/django ../django
export PYTHONPATH="$PWD/../upstream:$PWD/python/tests"
cd ../django/tests
python runtests.py --settings=django_rust_settings
```

Those settings also switch off Python's engine, so a call that didn't reach Rust would fail its test.

For the speed test, on mains power:

```sh
python tools/bench/make_inputs.py ../upstream
cargo build --release --example bench
python python/bench/run.py target/release/examples/bench > python/bench/results.json
python python/bench/run.py --report python/bench/results.json
```

## License

BSD 3-Clause, same as python-sqlparse. Like the rest of the repo, this package was written by [Claude Code](https://claude.com/claude-code). The licences of the Rust crates inside the wheel are in [THIRD_PARTY_LICENSES](https://github.com/HassanNadeem1122/sqlparse-rs/blob/main/python/THIRD_PARTY_LICENSES).
