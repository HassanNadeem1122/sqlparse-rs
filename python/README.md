# sqlparse-rust

`split` and `format` from [python-sqlparse](https://github.com/andialbrecht/sqlparse) 0.6.1, running in Rust. It uses [sqlparse-rs](https://github.com/HassanNadeem1122/sqlparse-rs), a port of that library.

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

If those two functions are all you use, you can swap the import:

```python
import sqlparse_rust as sqlparse
```

Read the [differences](#differences-from-python-sqlparse) first. Both libraries were compared 854,352 times without a difference turning up, and this one was 26 to 40 times faster on ordinary input.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/HassanNadeem1122/sqlparse-rs/main/docs/speed-python-dark.svg">
  <img alt="Reindenting 500 INSERT statements from Python. Python sqlparse takes 854 ms and sqlparse-rust takes 24 ms, which is 36 times faster." src="https://raw.githubusercontent.com/HassanNadeem1122/sqlparse-rs/main/docs/speed-python-light.svg" width="840">
</picture>

## Install

```sh
pip install sqlparse-rust
```

It needs Python 3.10 or newer. To build it yourself you need Rust 1.85 and [maturin](https://www.maturin.rs).

```sh
git clone https://github.com/HassanNadeem1122/sqlparse-rs
cd sqlparse-rs/python
pip install maturin
maturin build --release --locked --out dist
pip install --no-index --find-links dist sqlparse-rust
```

If you use Rust's GNU toolchain on Windows, the build may stop with `error calling dlltool`. Linking against Python's own import library gets past it:

```sh
export PYO3_USE_RAW_DYLIB=0
export RUSTFLAGS='-L native=C:\path\to\Python312\libs'
maturin build --release --locked --out dist
```

## What works

`split(sql, encoding=None, strip_semicolon=False)` returns a list of strings. `format(sql, encoding=None, **options)` returns a string and takes every option sqlparse 0.6.1 does, with the same defaults.

You can pass a `str`, `bytes` or an open text file. Bytes are decoded with `encoding`, or as UTF-8 if you don't give one. If they aren't valid UTF-8 it falls back to `unicode-escape`, like Python does.

Options are checked in the same order as in Python, and a bad one raises `sqlparse_rust.SQLParseError` with the same message. Python is loose in places and this copies it. For example `strip_comments=1` is fine but `strip_comments=None` is an error, and options it doesn't know are ignored. `right_margin` raises `NotImplementedError`, as it does in Python.

Other Python threads keep running during a call, because the GIL is released.

## What's missing

There is no `parse`, so if your code walks the token tree you still need python-sqlparse. Django does that when it inspects SQLite and MySQL tables, so this can't replace sqlparse inside Django. (Checked against Django's `main` branch at `bb4be85f88`.) The `sql`, `tokens`, `lexer`, `filters` and `engine` modules aren't here either.

## Differences from python-sqlparse

- A string with half a surrogate pair, such as `"\ud800"`, raises `UnicodeEncodeError`. Rust strings can't hold one.
- If you change Python's shared lexer or its grouping limits, this package won't notice.
- `SQLParseError` is its own class. Catching `sqlparse.exceptions.SQLParseError` won't catch it.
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

These ran on Python 3.12 on Windows. CI repeats a smaller set on Linux, and runs the last row on Python 3.10 and 3.14 as well. macOS, PyPy and free-threaded Python haven't been tried.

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

Going through Python costs about 11% on inputs like these, compared with calling the Rust library directly in the same runs. The hostile inputs from upstream's tests ranged from 9x to 200x. [results.json](https://github.com/HassanNadeem1122/sqlparse-rs/blob/main/python/bench/results.json) has every sample.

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

For the speed test, on mains power:

```sh
python tools/bench/make_inputs.py ../upstream
cargo build --release --example bench
python python/bench/run.py target/release/examples/bench > python/bench/results.json
python python/bench/run.py --report python/bench/results.json
```

## License

BSD 3-Clause, same as python-sqlparse. Like the rest of the repo, this package was written by [Claude Code](https://claude.com/claude-code). The licences of the Rust crates inside the wheel are in [THIRD_PARTY_LICENSES](https://github.com/HassanNadeem1122/sqlparse-rs/blob/main/python/THIRD_PARTY_LICENSES).
