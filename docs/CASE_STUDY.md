# Case study: porting python-sqlparse to Rust

## The pick

[python-sqlparse](https://github.com/andialbrecht/sqlparse) is a non-validating SQL parser, splitter and formatter. It has about 4,000 GitHub stars and a BSD licence, and PyPI served it 128 million times in the month before this port (pypistats.org, December 2026). Django lists it as a hard dependency: `BaseDatabaseOperations.prepare_sql_script` splits multi-statement SQL scripts with `sqlparse.split` and strips comments with `sqlparse.format`, and `format_debug_sql` calls `sqlparse.format(sql, reindent=True, keyword_case="upper")` (both in `django/db/backends/base/operations.py`).

The project dates from 2009 and is pure Python. In November 2026 its author [announced the end of maintenance](https://github.com/andialbrecht/sqlparse/discussions/945) and made 0.6.1 the final release. That makes it a fixed target: a port that reproduces 0.6.1 will not fall behind.

Pure Python also makes it slow. sqlparse runs an ordered list of about 50 regular expressions at every character position, then makes 25 grouping passes over the token list. On the machine used here it splits about 245,000 characters of SQL per second and parses about 82,000 (the 500-INSERT file below).

At 4,398 lines of library code and 3,816 lines of tests, it is also small enough to port completely.

## Goal

Output-for-output compatibility with sqlparse 0.6.1 (git `7d5bbe3`). Same tokens, same tree, same formatted text, including the bugs. If the port formatted SQL almost the same way, every difference would show up as a diff in someone's migration files. So when Python does something odd, the port copies it, with a comment saying why.

## What got built

| Part | Rust lines | Python lines it replaces |
|---|---:|---:|
| Lexer (`src/lexer.rs`) | 1,423 | 174 |
| Token tree (`src/sql.rs`) | 1,295 | 664 |
| Grouping engine (`src/grouping.rs`) | 765 | 544 |
| Filters (`src/filters/`) | 1,309 | 885 |
| Splitter, formatter, utils, token types, errors, entry points | 1,184 | 775 |
| CLI (`src/bin/sqlformat/`): argparse-compatible parser, codecs | 1,268 | 245 |
| Generated tables (keywords, Unicode classes, 61 codecs) | 2,913 | 1,111 (`keywords.py`) |
| **Library + CLI total** | **10,157** | **4,398** |
| Tests (`tests/*.rs`) | 5,853 | 3,816 |
| Differential harness, benchmarks, generators | 1,561 | - |

The Rust is longer mainly because of the lexer (next section) and because Python's dynamic dispatch (`getattr(self, '_process_' + name)`) becomes explicit `match` statements.

The code was written by an AI coding agent (Claude Code) working to a brief, as the README says. That is why this document is mostly about verification: with nobody reading each line as it was typed, the checks are the evidence.

## Design decisions

### A lexer without regexes

The obvious port is to feed the same patterns to Rust's `regex` crate. That doesn't work: sqlparse's patterns use lookbehind and lookahead (`(?<![\w"$])`, `(?=\s*\.(?!\d))`), which `regex` doesn't support. `fancy-regex` supports both by falling back to backtracking, which is the cost the port was meant to avoid. (That was a design judgement; no `fancy-regex` version was built or timed.)

So each of the 50 rules became a small hand-written matcher. The hard part was reproducing what Python's backtracking engine returns, which isn't always what the pattern looks like it means:

- `123abc` lexes as `12` (integer) + `3abc` (name). The integer rule is `(?![_A-ZÀ-Ü])-?\d+(?![_A-ZÀ-Ü])`: when a letter follows, the engine gives back one digit and the lookahead then sees a digit, so it passes.
- `1.5a` lexes as `1.` (float) + `5a`, by the same give-back.
- `'a''` (an unterminated string ending in a doubled quote) lexes as `'a'` + `'`. The regex consumes `''` as an escaped quote, hits the end, backtracks, and closes on the first quote of the pair.
- One rule, `(""|".*?[^\\]")`, can never match: it only runs after the rule before it failed, which only happens when no closing quote exists, and every branch needs one. It is kept as a no-op so that rule indexes stay identical to Python's (users insert custom rules by index).

Naive backtracking would make the string rules quadratic. But `'(''|\\'|[^'])*'` matches exactly when another quote exists anywhere later in the text, so one precomputed "last quote" offset is enough to reproduce Python's result in a single forward pass.

### Unicode classes taken from Python itself

`\w`, `\d` and `\s` in Python don't mean the same as Rust's `char::is_alphanumeric`, `is_numeric` and `is_whitespace`. The first differential run caught `²`: Rust calls it numeric, so the port lexed it as a number, but Python's `\d` only matches Unicode category Nd, so Python calls it part of a name. Python's whitespace also includes U+001C–U+001F, which Rust's doesn't.

`tools/gen_unicode.py` settles this by asking Python's `re` module about every code point and writing the answers out as range tables (63 ranges for `\d`, 744 for `\w`, 8 for `\s`). The lexer binary-searches them.

The same idea later fixed two bugs that the first published version shipped with (see [After the first published version](#after-the-first-published-version)): case folding and titlecase also turned out to need Python's answers instead of Rust's.

### An arena, and keeping Python's stale data

sqlparse's tree is made of mutable objects with parent pointers, and the grouping passes and filters rewrite it in place. In Rust that maps to an arena: every node lives in one `Vec` per statement, and nodes refer to each other by index. Grouping can then move children between lists without fighting the borrow checker, and a `Node` handle (tree reference plus index) gives read access with Python's method names.

Two Python behaviours look like bugs but had to stay, because formatted output depends on them:

1. A group's `value` is computed once, when the group is created. Later edits to its children (whitespace stripping, reindenting) don't update it. The output filters (`output_format='python'`) print group values, so with `reindent=True` the Python snippet shows the *original* spacing inside groups. The port keeps the cached value and computes `str()` from the leaves, exactly like Python.
2. The grouping loops iterate over a *snapshot* of the child list and map positions back with a running offset. Tokens that a new group has just swallowed are still visited and can become the "previous token" of the next step. A cleaner loop could group different tokens.

### Two kinds of type check

Python's `ttype in T.Name` matches `Name` and all its subtypes, but `ttype in (T.Name, T.String.Symbol)` (a tuple) matches only those exact types. sqlparse uses both forms, sometimes a few lines apart. Every call site in the port spells out which one it means (`is_a` for the subtree, `==` or `tt_any` for exact). Getting one wrong changes which tokens get grouped.

## How it was verified

### 1. Upstream's own test suite, ported

Upstream has 325 test functions in ten files (3,769 lines of pytest, or 3,816 with `conftest.py`). Four AI agents ported them in parallel, each with the same brief: port faithfully, don't touch `src/`, and if a test fails, check what real Python returns before calling it a port bug.

| Upstream file | Test functions | Ported | Not ported |
|---|---:|---:|---|
| `test_tokenize.py` | 27 | 27 | |
| `test_split.py` | 36 | 36 | |
| `test_grouping.py` | 62 | 62 | |
| `test_parse.py` | 52 | 52 | |
| `test_format.py` | 67 | 63 | 4 need invalid option values |
| `test_regressions.py` | 48 | 48 | |
| `test_cli.py` | 22 | 20 | 2 merged into neighbours |
| `test_dos_prevention.py` | 8 | 8 | |
| `test_keywords.py`, `test_utils.py` | 3 | 3 | |
| **Total** | **325** | **319** | **6** |

The two merged CLI tests exist upstream because `cli.main()` and `python -m sqlparse.cli` are separate entry points; one binary replaces both. The four dropped `test_format.py` tests pass invalid option values such as `keyword_case='foo'`, which Rust's typed options can't express; nine more such cases inside ported tests are marked in the file as not ported. Two ported tests are ignored: upstream marks them `xfail`, and they fail in Rust exactly as they fail in Python. A third `xfail` passes in both Python 0.6.1 and Rust, so it runs. Tests that relied on Python-only features were adapted and say so: a private `Lexer` in place of the global one, strings in place of streams.

These tests passed on their first run. That says less than it sounds like: the port was written from the same source the tests exercise, and a later review found that several upstream tests can't fail (they assert that `"SELECT"` appears in output whose input already contained it). Those now compare against Python's exact output.

### 2. Differential testing against Python

The differential harness (`tools/diff/`) runs Python sqlparse and the Rust port on the same inputs and compares 34 outputs per input: the token stream, `split()`, the full tree dump, names and aliases of every identifier and function, and `format()` under 30 option combinations (two lists of 15).

| Corpus | Inputs | Comparisons | Differences |
|---|---:|---:|---:|
| Every string literal in upstream's tests, every `tests/files/*.sql`, 3,000 template-generated queries | 4,008 | 136,272 | 0 |
| Random strings weighted toward quotes, comment markers, `$`, brackets, digits and awkward Unicode | 12,000 | 408,000 | 0 |
| Real SQL: [sqlfluff](https://github.com/sqlfluff/sqlfluff)'s test fixtures for 28 dialects, 18,130 statements (commit `89191c3`) | 2,513 | 85,442 | 0 |

The zeros are the state after fixing what the harness found: one bug before the first published version and three after it. Each is described in this document.

### 3. Invariants on random input

`tests/invariants.rs` checks properties that need no Python, on about 20,000 seeded random strings that include arbitrary Unicode: the tokens always rebuild the input, `parse` loses no text, `split` returns trimmed non-empty statements, and `format` under ten option sets never panics and fails only with a limit error. It also formats the deepest nesting the limits allow on a 1 MiB stack, the size of the main thread on Windows.

### 4. Audits

Two rounds of review compared the port with the Python API and scanned it for defects, using the coalmine audit skills and, in the second round, four reviewing agents working in parallel (one of them told to read the repository as a skeptical Rust engineer deciding whether to hire its author).

The first round, before release, found that the CLI rejected `--encoding latin-1` and decoded `latin1` and `ascii` as windows-1252; that the grouping limits, which Python lets callers raise, were constants; that the tree-editing methods were private; and that `match_regex` panicked on an invalid pattern.

## After the first published version

The first published version (commit `77ea697`) claimed "byte for byte" compatibility on the strength of 304,152 comparisons with no difference. A second round of testing, with inputs and options the first round hadn't used, showed that claim was too strong.

**Three more bugs in the library**, all in how Unicode letters change case:

| Input | Python | First release | Cause |
|---|---|---|---|
| `identifier_case="capitalize"` on a name starting with `ß` | `Ss...` | `SS...` | `str.capitalize()` titlecases the first letter. The port uppercased it. 135 code points differ. |
| The same option on `ΟΔΟΣ` | `Οδος` | `Οδοσ` | Lowercasing has a rule for a final sigma. The port lowercased one character at a time. |
| `1İx`, `@İname` | one token | two tokens | Python's regex engine folds `İ` (U+0130) to `i`, so it counts as a letter in `[A-Z]`. Rust's lowercase of `İ` is two characters, and the port's folding gave up on it. |

That version's own list of limits said that case folding "relies on Rust's simple case mapping agreeing with Python's". It didn't, for one letter out of 1.1 million code points. The fix is the same as for `\w` and `\d`: `tools/gen_unicode.py` now asks Python for every titlecase exception, and unit tests check the folding rules against Python's answer for every code point. The first round missed these because its 15 option combinations never used `capitalize` on identifiers and its random alphabet had no `İ`.

**Problems the reviewers found:**

- Deeply nested `BEGIN ... END` blocks reached three tree-walking passes that had no depth guard. With the token limit lifted, hostile input could overflow the stack. The passes now stop with Python's errors, and switch from the depth error to the recursion error at the same nesting (990 levels) as Python run from a plain script.
- Custom lexer rules were matched against a slice of the text, so a rule starting with `\b` or `^` behaved differently from Python's `pattern.match(text, pos)`.
- Tree-editing methods panicked on an out-of-range index where Python clamps.
- `format` held the whole input's tokens in memory. Python streams statement by statement. On a 32 MB file the port's peak memory was 862 MB; it is now 69 MB.
- The `sqlformat` CLI had 19 defects of its own: legacy encodings decoded with web-standard tables instead of Python's, an option could swallow the flag after it, and a non-Unicode filename, a closed pipe or a huge `--indent_width` could crash it. It now parses arguments the way argparse does, takes its single-byte codec tables from Python, and replays 229 command lines recorded from Python's tool as tests.
- Upstream's end of maintenance, and the unrelated `sqlparse` crate on crates.io, were missing from the README. The library pulled in the CLI's encoding dependency by default.
- The README's numbers could not all be reproduced from its own commands.

**Benchmarks redone.** Early benchmark runs reported a median speedup of 83x, which came from timing Python inside one long-running process on a laptop on battery; Windows slows such a process to about half speed. That number was never published and those runs were not kept, but the table that was (24x to 43x) came from the same battery-powered laptop and had wide spreads. The method section below describes the current measurement.

### Final count

414 tests pass, 0 fail and 2 are ignored (upstream's `xfail`s): 317 ported from upstream's suite and 97 written for this port (32 for API upstream doesn't cover, 10 invariants on random input, 22 for the CLI on any one operating system (two more are specific to Windows or to Unix), including the replay of 229 recorded Python command lines, 19 unit tests, 13 doctests and 1 for `right_margin`). The 629,714 differential comparisons show 0 differences. `cargo clippy` is clean with and without the `cli` feature. CI runs the tests on Linux, Windows and macOS, repeats the comparison against Python on a smaller corpus, regenerates the keyword and Unicode tables to check they are current, and checks licences and advisories.

## Performance

| Operation on 500 INSERTs | Python | Rust | Speedup | Spread over 5 passes |
|---|---:|---:|---:|---:|
| tokenize | 219.0 ms | 4.0 ms | 54x | 51x to 57x |
| split | 284.1 ms | 8.8 ms | 34x | 26x to 40x |
| parse | 850.8 ms | 23.5 ms | 35x | 32x to 41x |
| format | 301.7 ms | 7.9 ms | 38x | 32x to 43x |
| format_reindent | 973.2 ms | 28.1 ms | 35x | 29x to 39x |

Speedups by input, each the median of 5 paired passes:

| Input | tokenize | split | parse | format | format_reindent |
|---|---:|---:|---:|---:|---:|
| One short query (68 chars) | 52x | 36x | 39x | 33x | 38x |
| Stored procedure (3,065 chars) | 51x | 36x | 43x | 32x | 41x |
| Large SELECT (9,434 chars) | 51x | 28x | 33x | 28x | 30x |
| 500 INSERTs (69,531 chars) | 54x | 34x | 35x | 38x | 35x |
| 400 mixed statements (123,571 chars) | 49x | 32x | 27x | 35x | 30x |
| 4,000 INSERTs (563,173 chars) | 54x | 41x | 49x | 38x | 56x |

Across these 30 cells the port is 27x to 56x faster, with a median of 37x. Tokenizing alone is 49x to 54x. [BENCHMARKS.md](BENCHMARKS.md) has all 55 rows with times and spread, and [bench_results.json](bench_results.json) has every sample.

The largest file sits higher than the rest for a reason that is Python's, not the port's: going from 500 to 4,000 INSERTs is 8.1 times the text, and Python took 11.3 times as long to parse it and 12.9 times as long to reindent it, where Rust took 9.0 and 8.0. Why Python slows down was not investigated.

### Method

The machine is a laptop with an 11th Gen Intel Core i7-1185G7 @ 3.00GHz, running Windows 11 on mains power, with Python 3.12.10 and rustc 1.100.1. For each input and operation, one pass takes a Python sample and then a Rust sample of the same length, each in a fresh process that warms up first and opts out of Windows power throttling. The speedup is the median ratio over 5 passes.

Earlier versions of the benchmark script flattered Rust. They were caught before anything was published, but only just. One version timed Python in a single long-running process, which Windows slows to about half speed on battery, and reported a median of 83x. Another gave Rust 0.3-second samples against several seconds for Python. The sign that something was off: Python appeared to parse 500 statements no faster than 1,000. The first published table, measured on battery with the paired method, gave 24x to 43x with wide spreads. This one, on mains, is steadier and a little higher.

### Memory

The first published version tokenized the whole input before processing any statement. Formatting a 32 MB file of INSERTs peaked at 862 MB (commit `77ea697`, measured with `tools/bench/peak_memory.py`). Statements are now built, formatted and released one at a time, as Python's generators do, and the same run peaks at 69 MB (the input and the output are about 32 MB each). `parse` still returns every statement, so its memory grows with the input.

### Adversarial inputs

These come from upstream's denial-of-service tests. Where Python rejects the input, Rust rejects it with the same message.

| Input | Slowest speedup | Fastest speedup |
|---|---:|---:|
| 1,000 nested parentheses | 15x (format_reindent) | 85x (tokenize) |
| 400 nested CASEs | 13x (format_reindent) | 54x (tokenize) |
| 20,000 unclosed quotes | 68x (split) | 237x (tokenize) |
| 15,000 columns | 35x (split) | 51x (tokenize) |
| 1,000 tuples in an IN list | 9x (format_reindent) | 74x (tokenize) |

The weakest result is reindenting `WHERE (a, b) IN ((1, 2), (2, 4), ...)`. That list stays on one line, and to place each tuple the filter measures everything before it on the line. Python does the same. The work grows with the square of the list: with the token limit lifted, Rust took 58 ms for 1,000 tuples, 221 ms for 2,000 and 976 ms for 4,000 (an earlier run, on battery). The default limit of 10,000 tokens stops it before 2,000 tuples. Caching the line width would fix it, but at some risk of changing output, so it hasn't been done.

### What made the lexer faster

The first version tried all 50 rules at every position. Now each rule has a cheap check on the first byte, and keyword lookup uses a simpler hash. Built from commits `ef44a7f` and `dd7d698` and run alternately, the two versions tokenized `huge_select.sql` in 2.7 ms and 0.8 ms (on battery; not re-measured).

## Differences from Python

These are deliberate:

- **Typed options.** Most invalid option values are compile errors instead of runtime `SQLParseError`s.
- **No global lexer.** Custom keywords and rules go on a `Lexer` you pass to `parse_with` / `format_with` / `split_with`. This also makes concurrent use with different dialects safe.
- **Strings only.** No `parsestream(file)` and no `encoding=` argument in the library; read the file first. The CLI handles encodings.
- **Custom regex rules** use the `regex` crate's syntax, so no lookbehind or backreferences.
- **Closed set of token types.** Python can invent new types at runtime (`T.Keyword.Foo`); here `TokenType` is an enum.
- **Recursion limits.** Python's deepest nesting is set by the interpreter's recursion limit, which depends on the operation: with the depth limit off, Python 3.12 parses about 900 nested parentheses but fails to reindent 400. The port accepts 500 for every operation. It also formats a chain of 1,000 `BETWEEN`s, which Python refuses.
- **CLI output** is UTF-8 with `\n` line endings on every platform, undecodable input is an error message rather than a traceback, and `--version` prints this crate's version.

## Limits of this evidence

- **No difference found is not proof of none.** The first published version made that mistake. 18,521 inputs is a small sample of all SQL, the random inputs use a fixed alphabet, and only 30 of the thousands of option combinations are compared.
- **Case conversion follows the Rust compiler's Unicode tables.** Python 3.12 uses Unicode 15.0, and other Python versions ship other Unicode versions, so Python's own output is not fixed either. Letters whose case pairs were added to Unicode later (for example `ɤ`, U+0264, in Unicode 16) convert differently under `identifier_case`. The lexer's `\w`, `\d` and titlecase tables are fixed at Python 3.12's.
- **Compatibility is measured against sqlparse 0.6.1 on Python 3.12 only.**
- **The CLI's encodings are exact only for the codecs listed in the guide.** The East Asian multi-byte codecs use WHATWG tables, which differ from Python's for a few characters.
- **The public API is a transliteration.** Method names, boolean arguments and `Vec`-returning accessors follow Python. A Rust-first design would use spans instead of a `String` per token and would not expose the grouping passes.
- **Benchmarks come from one Windows laptop.** Nothing has been measured on Linux or on another CPU.
- **The Python bindings cover `split` and `format` only.** [`python/`](../python/README.md) was added after this study and has its own tests. `parse` is not bound, so Django cannot use it in place of python-sqlparse, and converting the tree to Python objects would eat into the speedup.
