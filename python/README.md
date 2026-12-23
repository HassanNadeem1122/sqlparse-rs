# sqlparse-rust

`split()` and `format()` from [python-sqlparse](https://github.com/andialbrecht/sqlparse) 0.6.1 for Python, run by [sqlparse-rs](https://github.com/HassanNadeem1122/sqlparse-rs), a Rust port of that library.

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

Both functions take the arguments of `sqlparse.split` and `sqlparse.format`. On every input tested they returned what python-sqlparse returns and raised what it raises (854,352 comparisons, 0 differences). They should be much faster, but the speed has not been measured yet: see [Speed](#speed).

This is a first version and it covers those two functions only. `parse()` is not here. The package is not on PyPI, so you build it from source.

An AI coding agent, [Claude Code](https://claude.com/claude-code), wrote this code, as it did the rest of the repository. Each claim on this page comes with the command that checks it.

## What it covers

- `split(sql, encoding=None, strip_semicolon=False)` returns a list of statements.
- `format(sql, encoding=None, **options)` returns the formatted text. It accepts every option of 0.6.1 with the same defaults: `keyword_case`, `identifier_case`, `output_format`, `strip_comments`, `use_space_around_operators`, `strip_whitespace`, `truncate_strings`, `truncate_char`, `reindent`, `reindent_aligned`, `indent_columns`, `indent_after_first`, `indent_tabs`, `indent_width`, `wrap_after`, `comma_first` and `compact`.
- `sql` can be a `str`, `bytes` (decoded with `encoding`, or as UTF-8 with Python's fallback to `unicode-escape`), or a text stream such as an open file.
- Options are checked the way `sqlparse/formatter.py` checks them, in the same order. An invalid value raises `SQLParseError` with Python's message, for example `Invalid value for keyword_case: 'foo'`. Python's loose spots are kept too: `strip_comments=1` is accepted, `strip_comments=None` is not, unknown options are ignored, and `right_margin` raises `NotImplementedError`.
- `sqlparse_rust.SQLParseError`, also importable as `sqlparse_rust.exceptions.SQLParseError`.
- The GIL is released while the Rust code runs, so other Python threads keep going during a long `format`.

## What it does not cover

- `parse()` and `parsestream()`. There is no token tree in this version, and no stand-in for one: `sqlparse_rust.parse` does not exist. Code that walks tokens still needs python-sqlparse.
- That includes Django. Its `main` branch (commit `bb4be85f88`, 22 December 2026) calls `sqlparse.split` and `sqlparse.format` in `django/db/backends/base/operations.py`, and `sqlparse.parse` in the SQLite and MySQL introspection modules. So this package cannot replace sqlparse inside Django. Using it next to Django has not been tried.
- `sqlparse.sql`, `sqlparse.tokens`, `sqlparse.lexer`, `sqlparse.filters`, `sqlparse.engine` and the `sqlformat` command. The Rust crate has its own [`sqlformat`](../README.md#install).

## Known differences from python-sqlparse

1. A `str` that holds half of a surrogate pair, such as `"\ud800"`, raises `UnicodeEncodeError`, whether it is the SQL or the `truncate_char` option. Rust strings are UTF-8 and cannot hold one. Python passes it through.
2. Changes to Python's shared lexer are not seen. `Lexer.get_default_instance().add_keywords(...)`, `set_SQL_REGEX(...)` and the module limits `MAX_GROUPING_DEPTH` and `MAX_GROUPING_TOKENS` have no effect here. The bindings always use the default keywords, rules and limits.
3. `SQLParseError` is a separate class with the same base. `except sqlparse.exceptions.SQLParseError` does not catch it.
4. Upper and lower case follow the Unicode tables of the Rust compiler, Python's follow the Python version. Letters that gained a case pair recently differ: `identifier_case="upper"` changes `ɤ` (U+0264) here and leaves it alone on Python 3.12.
5. Python's recursion limit counts the caller's own stack. SQL with hundreds of nested `BEGIN` blocks can raise `Maximum recursion depth exceeded` in Python when called from deep code, where this package reports `Maximum grouping depth exceeded (100).` Both are `SQLParseError`.
6. Integer options above 2,147,483,647 are treated as 2,147,483,647. No test found a case where that changes a result.
7. If the process runs out of memory, Rust aborts it where Python raises `MemoryError`. This is how Rust allocates by default. It was not tested.

The first five have tests in `tests/test_api.py` (`KnownDifferences` and `Package`).

The wheel uses the stable ABI of CPython 3.10 and later. All the results on this page come from Python 3.12. CI also runs `tests/test_api.py` on 3.10 and 3.14, but not the large comparison. PyPy, free-threaded builds and macOS are not tested.

## How it was checked

The test calls both libraries in one process and compares what each call does. A comparison passes when both return equal values, or both raise the same exception type with the same message.

| Check | Result |
|---|---|
| Generated SQL and upstream's own test strings (4,008 inputs) | 128,256 comparisons, 0 differences |
| Random strings, seeds 7 and 2026 (12,000 and 8,000 inputs) | 640,000 comparisons, 0 differences |
| Real SQL: sqlfluff's fixtures for 28 dialects (2,513 files) | 80,416 comparisons, 0 differences |
| Option values, input types and errors (`tests/test_api.py`) | 5,680 comparisons, 0 differences |

For each input the first three rows compare `split(sql)`, `split(sql, strip_semicolon=True)` and `format` under the 30 option sets in `tools/diff/options.json` and `options2.json`. No input in those corpora makes either library raise, so the last row is what covers errors: it passes 53 values (`None`, `2`, `1.0`, `'UPPER'`, `b'upper'`, `10**30`, a `str` subclass and so on) to each of the 18 options, pairs up invalid options to check which one is reported, and tries `bytes`, streams and wrong types as input.

The claim is "no difference found". That is weaker than "none exists".

## Speed

Not measured yet. The benchmark needs the laptop on mains power, and it was on battery when this was written.

Do not read the main README's figures (27x to 56x) as the speed of this package. Those time the Rust library called from Rust. A Python call also pays for checking the arguments, converting the `str` to UTF-8 and building the result as Python objects. What that costs is what the benchmark is for.

`bench/run.py` uses the paired method of `tools/bench/run_all.py`. Each pass takes three samples of equal length, back to back and each in a fresh process: python-sqlparse, these bindings called from Python, and the Rust library alone. It reports the median of 5 passes. The commands are under [Reproducing the checks](#reproducing-the-checks).

## Install from source

You need Rust 1.85 or later, Python 3.10 or later, and [maturin](https://www.maturin.rs).

```sh
git clone https://github.com/HassanNadeem1122/sqlparse-rs
cd sqlparse-rs/python
pip install maturin
maturin build --release --locked --out dist
pip install --no-index --find-links dist sqlparse-rust
```

These steps were run on Windows 11 with Python 3.12 and maturin 1.17.0, and CI runs them on Linux.

On Windows with Rust's GNU toolchain (`x86_64-pc-windows-gnu`) and no MinGW binutils installed, the build stops at `error calling dlltool`. Link against Python's own import library instead:

```sh
export PYO3_USE_RAW_DYLIB=0
export RUSTFLAGS='-L native=C:\path\to\Python312\libs'
maturin build --release --locked --out dist
```

The MSVC toolchain should not need this. That was not tested.

## Using it in place of sqlparse

If your code calls only `split` and `format`, change the import:

```python
import sqlparse_rust as sqlparse

statements = sqlparse.split(script, strip_semicolon=True)
pretty = sqlparse.format(statements[0], reindent=True, keyword_case="upper")
```

Catch `sqlparse_rust.SQLParseError`, and read the list of differences above first.

## Reproducing the checks

From the repository root, with the wheel installed and python-sqlparse checked out at the commit the port targets (see the [main README](../README.md#reproducing-the-checks)):

```sh
export PYTHONPATH=../upstream

python -m unittest discover -s python/tests -v               # options, inputs, errors

python tools/diff/corpus.py ../upstream 3000                 # writes tools/diff/corpus.json
python tools/diff/fuzz_corpus.py fuzz.json 12000 7           # 12,000 random strings, seed 7
python tools/diff/fuzz_corpus.py fuzz2026.json 8000 2026     # 8,000 more, seed 2026
python python/tests/differential.py tools/diff/corpus.json fuzz.json fuzz2026.json

# Speed: on mains power, with the Rust benchmark built
python tools/bench/make_inputs.py ../upstream
cargo build --release --example bench
python python/bench/run.py target/release/examples/bench > python/bench/results.json
python python/bench/run.py --report python/bench/results.json
```

`differential.py` takes any number of corpus files. `tools/diff/dir_corpus.py` builds one from a folder of `.sql` files, which is how the sqlfluff row was made.

## Licence

BSD 3-Clause, the same as python-sqlparse and sqlparse-rs. The wheel carries `LICENSE`, `NOTICE` and `AUTHORS`.
