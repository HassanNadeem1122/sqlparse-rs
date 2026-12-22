# Case study: porting python-sqlparse to Rust

## The pick

[python-sqlparse](https://github.com/andialbrecht/sqlparse) is a non-validating SQL parser, splitter and formatter. It has about 4,000 GitHub stars and a BSD licence, and PyPI served it 128 million times in the month before this port (pypistats.org, December 2026). Django lists it as a hard dependency: `DatabaseOperations.prepare_sql_script` splits multi-statement SQL scripts with `sqlparse.split` and strips comments with `sqlparse.format`, and `format_debug_sql` calls `sqlparse.format(sql, reindent=True, keyword_case="upper")` (both in `django/db/backends/base/operations.py`). The project has been maintained since 2009 and is pure Python.

Pure Python makes it slow. sqlparse runs an ordered list of about 50 regular expressions at every character position, then makes 25 grouping passes over the token list. On the machine used here it splits about 126,000 characters of SQL per second and parses about 44,000 (from the 500-INSERT file below). That is fine for one query. At that rate, splitting a 50 MB dump takes over six minutes.

At 4,398 lines of library code and 3,816 lines of tests, it is also small enough to port completely.

## Goal

Output-for-output compatibility with sqlparse 0.6.1 (git `7d5bbe3`). Same tokens, same tree, same formatted text, byte for byte, including the bugs. If the port formatted SQL almost the same way, every difference would show up as a diff in someone's migration files. So when Python does something odd, the port copies it, with a comment saying why.

## What got built

| Part | Rust lines | Python lines it replaces |
|---|---:|---:|
| Lexer (`src/lexer.rs`) | 1,292 | 174 |
| Token tree (`src/sql.rs`) | 1,264 | 664 |
| Grouping engine (`src/grouping.rs`) | 704 | 544 |
| Filters (`src/filters/`) | 1,247 | 885 |
| Splitter, formatter, utils, token types, errors, entry points | 1,089 | 775 |
| CLI (`src/bin/sqlformat.rs`) | 477 | 245 |
| Generated tables (keywords, Unicode classes) | 1,679 | 1,111 (`keywords.py`, including the regex list) |
| **Library + CLI total** | **7,752** | **4,398** |
| Tests (`tests/`) | 4,711 | 3,816 |
| Differential harness, benchmarks, generators | 931 | - |

That is about 13,400 lines in total. The Rust is longer mainly because of the lexer (next section) and because Python's dynamic dispatch (`getattr(self, '_process_' + name)`) becomes explicit `match` statements.

## Design decisions

### A lexer without regexes

The obvious port is to feed the same patterns to Rust's `regex` crate. That doesn't work: sqlparse's patterns use lookbehind and lookahead (`(?<![\w"$])`, `(?=\s*\.(?!\d))`), which `regex` doesn't support. `fancy-regex` supports both by falling back to backtracking, which is the cost the port was meant to avoid. (That was a design judgement; no `fancy-regex` version was built or timed.)

So each of the 50 rules became a small hand-written matcher. The hard part was reproducing what Python's backtracking engine returns, which isn't always what the pattern looks like it means:

- `123abc` lexes as `12` (integer) + `3abc` (name). The integer rule is `-?\d+(?![_A-ZÀ-Ü])`: when a letter follows, the engine gives back one digit and the lookahead then sees a digit, so it passes.
- `1.5a` lexes as `1.` (float) + `5a`, by the same give-back.
- `'a''` (an unterminated string ending in a doubled quote) lexes as `'a'` + `'`. The regex consumes `''` as an escaped quote, hits the end, backtracks, and closes on the first quote of the pair.
- One rule, `(""|".*?[^\\]")`, can never match: it only runs after the rule before it failed, which only happens when no closing quote exists, and every branch needs one. It is kept as a no-op so that rule indexes stay identical to Python's (users insert custom rules by index).

Naive backtracking would make the string rules quadratic. But `'(''|\\'|[^'])*'` matches exactly when another quote exists anywhere later in the text, so one precomputed "last quote" offset is enough to reproduce Python's result in a single forward pass.

### Unicode classes taken from Python itself

`\w`, `\d` and `\s` in Python don't mean the same as Rust's `char::is_alphanumeric`, `is_numeric` and `is_whitespace`. The first differential run caught `²`: Rust calls it numeric, so the port lexed it as a number, but Python's `\d` only matches Unicode category Nd, so Python calls it part of a name. Python's whitespace also includes U+001C–U+001F, which Rust's doesn't.

`tools/gen_unicode.py` settles this by asking Python's `re` module about every code point and writing the answers out as range tables (63 ranges for `\d`, 744 for `\w`, 8 for `\s`). The lexer binary-searches them.

### An arena, and keeping Python's stale data

sqlparse's tree is made of mutable objects with parent pointers, and the grouping passes and filters rewrite it in place. In Rust that maps to an arena: every node lives in one `Vec` per statement, and nodes refer to each other by index. Grouping can then move children between lists without fighting the borrow checker, and a `Node` handle (tree reference plus index) gives read access with Python's method names.

Two Python behaviours look like bugs but had to stay, because formatted output depends on them:

1. A group's `value` is computed once, when the group is created. Later edits to its children (whitespace stripping, reindenting) don't update it. The output filters (`output_format='python'`) print group values, so with `reindent=True` the Python snippet shows the *original* spacing inside groups. The port keeps the cached value and computes `str()` from the leaves, exactly like Python.
2. The grouping loops iterate over a *snapshot* of the child list and map positions back with a running offset. Tokens that a new group has just swallowed are still visited and can become the "previous token" of the next step. A cleaner loop could group different tokens.

### Two kinds of type check

Python's `ttype in T.Name` matches `Name` and all its subtypes, but `ttype in (T.Name, T.String.Symbol)` (a tuple) matches only those exact types. sqlparse uses both forms, sometimes a few lines apart. Every call site in the port spells out which one it means (`is_a` for the subtree, `==` or `tt_any` for exact). Getting one wrong changes which tokens get grouped.

## How it was verified

There were four layers. The ported upstream suite passed on its first run and found no port bugs. The other three each found something.

### 1. Upstream's own test suite, ported

All ten test files (3,816 lines of pytest) were ported to Rust integration tests. Four AI agents did this in parallel, each with the same brief: port faithfully, don't touch `src/`, and if a test fails, check what real Python returns before calling it a port bug.

| File | Rust tests | Pass | Ignored |
|---|---:|---:|---:|
| `test_tokenize.py` | 27 | 27 | 0 |
| `test_split.py` | 36 | 36 | 0 |
| `test_grouping.py` | 62 | 62 | 0 |
| `test_parse.py` | 52 | 52 | 0 |
| `test_format.py` | 64 | 62 | 2 |
| `test_regressions.py` | 48 | 47 | 1 |
| `test_cli.py` | 22 | 22 | 0 |
| `test_dos_prevention.py` | 8 | 8 | 0 |
| `test_keywords.py`, `test_utils.py` | 3 | 3 | 0 |
| **Total** | **322** | **319** | **3** |

One of the `format` tests is an addition: it checks the error that `right_margin` returns. The three ignored tests are the ones upstream marks `xfail`. Two still fail in Rust in exactly the way they fail in Python. The third (`test_issue484_comments_and_newlines`) actually passes in both Python 0.6.1 and Rust, so upstream's `xfail` marker is out of date.

What couldn't be ported directly: 13 cases in `test_format.py` that pass invalid option *values* (`keyword_case='foo'`, `reindent=2`, `indent_width='foo'`). Rust's typed options make those mistakes impossible to express, so they're listed in the file as not ported, with the reason. One `remove_quotes(None)` case was dropped for the same reason.

### 2. Differential testing against Python

The differential harness (`tools/diff/`) runs Python sqlparse and the Rust port on the same inputs and compares 19 outputs per input: the token stream, `split()`, the full tree dump, names and aliases of every identifier and function, and `format()` under 15 option combinations.

| Corpus | Inputs | Comparisons | Mismatches |
|---|---:|---:|---:|
| Every string literal in upstream's tests, every `tests/files/*.sql`, 3,000 template-generated queries | 4,008 | 76,152 | 0 |
| Character-level fuzz: random strings weighted toward quotes, comment markers, `$`, brackets, digits, odd Unicode | 12,000 | 228,000 | 0 |

The first run had 3 mismatches, all from one input containing `²` (the Unicode issue above). Every run since that fix has had zero, including the runs after each performance change below.

### 3. Drift audit

The coalmine `drift-canary` skill compared the Python public API with the Rust one, looking for breaking changes and untested surface. It found:

| Severity | Finding | Fix |
|---|---|---|
| HIGH | CLI `--encoding latin-1` was rejected outright, and `latin1` / `iso-8859-1` / `ascii` decoded as windows-1252. `encoding_rs` follows the WHATWG standard, which maps those names to windows-1252; Python doesn't. Bytes 0x80–0x9F came out as `€`, `Ÿ`, ... instead of control characters. | The CLI now resolves Python codec names itself: byte-for-byte latin-1, strict ascii, Python's cp1252 (which leaves five bytes undefined). Tested against Python's own decoding. |
| CRITICAL (contract) | Python lets callers raise or disable the grouping limits (`MAX_GROUPING_TOKENS = None`). The port had them as constants, so a script with more than 10,000 tokens in one list could not be parsed at all. | `Limits` on the `Lexer`, defaulting to Python's values, plus a hard recursion ceiling so `max_depth: None` can't overflow the stack (tested on a 1 MiB stack). |
| MEDIUM | The tree-editing methods (`group_tokens`, `insert_before`, ...) were crate-private, so users couldn't write custom filters the way Python users do. | Made public under Python's names, with Python's semantics documented. |
| - | About 17 public functions had no test. | `tests/port_extras.rs`, with expected values taken from Python. |

A second pass, run on the finished code, diffed all 55 public Python names against the Rust source, visibility included. It found two more gaps: `token_not_matching` existed but was crate-private, and nothing public matched Python's `token_matching(funcs, idx)`, which searches *from* `idx` rather than after it (a test agent had worked around this by slicing by hand). Both are now public and tested. A `rot-canary` code-health scan in the same round found that `Node::match_regex` panicked on an invalid user pattern where Python raises `re.error`. It now returns a `Result` and compiles patterns lazily, as Python does.

Not changed, by design: there is no global mutable lexer (Python's `Lexer.get_default_instance().add_keywords(...)` changes parsing for the whole process; here you pass a `Lexer`), and the library takes strings, not file objects or bytes.

### 4. Doctests and a code-health scan

Every example in the guide was run through Python first, which caught a wrong one: the draft claimed a `-- comment` after a semicolon stays with the previous statement, but sqlparse starts a new statement at the line break. The Rust examples now run as doctests, so they fail the build if the code changes under them. The `rot-canary` scans found nothing in the test files; their one library finding, the `match_regex` panic, is covered above.

### Final count

371 tests pass, 0 fail and 3 are ignored (upstream's xfails): 319 from upstream's suite, 26 for the extra API, 16 unit tests and 10 doctests. The 304,152 differential comparisons have zero mismatches, and `cargo clippy --all-targets` is clean.

## Performance

| Operation on `dump_500.sql` | Python | Rust | Speedup |
|---|---:|---:|---:|
| tokenize | 467.3 ms | 6.3 ms | 74x |
| split | 552.8 ms | 15.8 ms | 34x |
| parse | 1.59 s | 42.3 ms | 36x |
| format | 460.7 ms | 11.5 ms | 37x |
| format_reindent | 1.63 s | 43.2 ms | 43x |

Speedups for ordinary SQL, by input:

| Input | tokenize | split | parse | format | format_reindent |
|---|---:|---:|---:|---:|---:|
| One short query (68 chars) | 69x | 35x | 38x | 34x | 41x |
| Stored procedure (3,065 chars) | 60x | 30x | 40x | 33x | 38x |
| Large SELECT (9,434 chars) | 66x | 27x | 33x | 24x | 30x |
| 500 INSERTs (69,531 chars) | 74x | 34x | 36x | 37x | 43x |
| 400 mixed statements (123,571 chars) | 56x | 31x | 33x | 30x | 40x |

So splitting, parsing and formatting run 24x to 43x faster, and tokenizing alone 56x to 74x. [BENCHMARKS.md](BENCHMARKS.md) has all 55 rows with times and ranges.

### Method

The machine is a laptop with an Intel i7-1185G7, running Windows 11 and Python 3.12.10 on battery with other apps open. For each input and operation, one pass takes a Python sample and then a Rust sample of the same length, each in a fresh process that warms up first. The speedup is the median ratio over 5 passes.

Earlier versions of the benchmark script flattered Rust. One timed Python in a single long-running process, which Windows slows to about half speed on battery, and it reported a median of 83x. Another gave Rust 0.3-second samples against several seconds for Python, which probably let Rust run in the CPU's short bursts of full speed. The giveaway was that Python appeared to parse 500 statements no faster than 1,000.

One row still shows this. On the 563,173-character `dump_4000.sql`, Python took 13 times as long to parse 8 times as much SQL as `dump_500.sql`, while Rust took 8 times as long. The 50x to 74x speedups measured there are probably too high, so they are left out of the figures above.

### Adversarial inputs

These come from upstream's denial-of-service tests. Where Python rejects the input, Rust rejects it with the same message.

| Input | Slowest speedup | Fastest speedup |
|---|---:|---:|
| 1,000 nested parentheses | 17x (format_reindent) | 170x (tokenize) |
| 400 nested CASEs | 15x (parse) | 68x (tokenize) |
| 20,000 unclosed quotes | 47x (split) | 207x (tokenize) |
| 15,000 columns | 37x (format) | 63x (tokenize) |
| 1,000 tuples in an IN list | 9x (format_reindent) | 135x (tokenize) |

The weakest result is reindenting `WHERE (a, b) IN ((1, 2), (2, 4), ...)`. That list stays on one line, and to place each tuple the filter measures everything before it on the line. Python does the same. The work grows with the square of the list: with the token limit lifted, Rust took 58 ms for 1,000 tuples, 221 ms for 2,000 and 976 ms for 4,000. The default limit of 10,000 tokens stops it before 2,000 tuples. Caching the line width would fix it, but at some risk of changing output, so it hasn't been done.

### What made the lexer faster

The first version tried all 50 rules at every position. Now each rule has a cheap check on the first byte, and keyword lookup uses a simpler hash. Built side by side and run alternately, the two versions tokenized `huge_select.sql` in 2.7 ms and 0.8 ms.

## Differences from Python

These are deliberate:

- **Typed options.** Most invalid option values are compile errors instead of runtime `SQLParseError`s.
- **No global lexer.** Custom keywords and rules go on a `Lexer` you pass to `parse_with` / `format_with` / `split_with`. This also makes concurrent use with different dialects safe.
- **Strings only.** No `parsestream(file)` and no `encoding=` argument in the library; read the file first. The CLI handles encodings.
- **Custom regex rules** use the `regex` crate, so no lookbehind.
- **Closed set of token types.** Python can invent new types at runtime (`T.Keyword.Foo`); here `TokenType` is an enum.
- **CLI output** is UTF-8 with `\n` line endings on every platform, and undecodable input is an error message rather than a traceback.

## Limits of this evidence

- **Benchmarks come from one Windows laptop with other apps running.** Alternating the two implementations keeps the ratios fair, but absolute times moved by a factor of two or more between runs. Nothing has been measured on Linux or on another CPU.
- **Compatibility is measured against sqlparse 0.6.1 only.** Older versions differ (for example in the DoS limits and the PHP `$` escaping).
- **The fuzz corpus is broad, not exhaustive.** Zero mismatches on 16,008 inputs doesn't prove there are none. Unicode input outside the fuzz alphabet is covered by the generated character tables, but case folding (`ſ` matching `S`) relies on Rust's simple case mapping agreeing with Python's.
- **Unicode tables are from Python 3.12 (Unicode 15.0).** A different Python version could classify a handful of new code points differently.
- **No Python bindings yet.** The Rust crate and the CLI are usable today; a PyO3 wrapper that Django could import has not been built or measured, and converting the tree to Python objects would eat into the speedup.
