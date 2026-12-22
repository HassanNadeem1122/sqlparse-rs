# Case study: porting python-sqlparse to Rust

## The pick

[python-sqlparse](https://github.com/andialbrecht/sqlparse) is a non-validating SQL parser, splitter and formatter. It has about 4,000 GitHub stars and a BSD licence, and PyPI served it 128 million times in the month before this port (pypistats.org, December 2026). Much of that comes from Django, which lists it as a hard dependency: `DatabaseOperations.prepare_sql_script` splits multi-statement SQL scripts with `sqlparse.split` and strips comments with `sqlparse.format`, and `format_debug_sql` calls `sqlparse.format(sql, reindent=True, keyword_case="upper")` (both in `django/db/backends/base/operations.py`). The project has been maintained since 2009 and is pure Python.

That last part is the problem. sqlparse runs an ordered list of about 50 regular expressions at every character position, then makes 25 grouping passes over the token list. On the machine used here it splits about 270 KB of SQL per second and parses about 70 KB per second (figures from the benchmark below). That is fine for one query and painful for a 50 MB migration dump, a formatter running on save, or a server that formats every query it logs.

The library is also the right size for a port: 4,398 lines of library code and 3,816 lines of tests. Big enough to matter, small enough to port completely instead of partially.

## Goal

Output-for-output compatibility with sqlparse 0.6.1 (git `7d5bbe3`). Same tokens, same tree, same formatted text, byte for byte, including the bugs. A port that formats SQL "almost the same" is useless as a drop-in: every difference shows up as a diff in someone's migration files.

So the rule throughout was: when Python does something odd, copy it and write a comment saying why.

## What got built

| Part | Rust lines | Python lines it replaces |
|---|---:|---:|
| Lexer (`src/lexer.rs`) | 1,292 | 174 + regex table from `keywords.py` |
| Token tree (`src/sql.rs`) | 1,224 | 664 |
| Grouping engine (`src/grouping.rs`) | 704 | 544 |
| Filters (`src/filters/`) | 1,246 | 846 |
| Splitter, formatter, utils, token types | 927 | 694 |
| CLI (`src/bin/sqlformat.rs`) | 477 | 245 |
| Generated tables (keywords, Unicode classes) | 1,679 | (`keywords.py` dicts, Python's `re`) |
| **Library + CLI total** | **7,685** | **4,398** |
| Tests (`tests/`) | 4,687 | 3,816 |
| Differential harness, benchmarks, generators | 750 | - |

About 13,100 lines in total. The Rust is longer mainly because of the lexer (next section) and because Python's dynamic dispatch (`getattr(self, '_process_' + name)`) becomes explicit `match` statements.

## Design decisions

### A lexer without regexes

The obvious port is to feed the same patterns to Rust's `regex` crate. That doesn't work: sqlparse's patterns use lookbehind and lookahead (`(?<![\w"$])`, `(?=\s*\.(?!\d))`), which `regex` doesn't support. `fancy-regex` does, but it has no cheap anchored match at an arbitrary offset that also sees the text before it, and Python's `pattern.match(text, pos)` relies on exactly that.

So each of the 50 rules became a small hand-written matcher. The hard part was reproducing what Python's *backtracking* engine returns, not what the pattern looks like it means. Some results surprised me:

- `123abc` lexes as `12` (integer) + `3abc` (name). The integer rule is `-?\d+(?![_A-ZÀ-Ü])`: when a letter follows, the engine gives back one digit and the lookahead then sees a digit, so it passes.
- `1.5a` lexes as `1.` (float) + `5a`, by the same give-back.
- `'a''` (an unterminated string ending in a doubled quote) lexes as `'a'` + `'`. The regex consumes `''` as an escaped quote, hits the end, backtracks, and closes on the first quote of the pair.
- One rule, `(""|".*?[^\\]")`, can never match: it only runs after the rule before it failed, which only happens when no closing quote exists, and every branch needs one. It is kept as a no-op so that rule indexes stay identical to Python's (users insert custom rules by index).

For the string rules, naive backtracking would be quadratic. A short proof showed that `'(''|\\'|[^'])*'` matches exactly when another quote exists anywhere later in the text. That means one precomputed "last quote" offset is enough to replay Python's backtracking decisions in a single forward pass.

### Unicode classes taken from Python itself

`\w`, `\d` and `\s` in Python don't mean the same as Rust's `char::is_alphanumeric`, `is_numeric` and `is_whitespace`. The first differential run caught `²`: Rust calls it numeric, so the port lexed it as a number, but Python's `\d` only matches Unicode category Nd, so Python calls it part of a name. Python's whitespace also includes U+001C–U+001F, which Rust's doesn't.

Rather than reason about Unicode categories, `tools/gen_unicode.py` asks Python's `re` module about every code point and writes the answers out as range tables (63 ranges for `\d`, 744 for `\w`, 8 for `\s`). The lexer binary-searches them.

### An arena, and keeping Python's stale data

sqlparse's tree is a web of mutable objects with parent pointers, rewritten in place by the grouping passes and filters. In Rust that maps to an arena: every node lives in one `Vec` per statement, and nodes refer to each other by index. Grouping can then move children between lists without fighting the borrow checker, and a `Node` handle (tree reference plus index) gives read access with Python's method names.

Two Python behaviours look like bugs but had to stay, because formatted output depends on them:

1. A group's `value` is computed once, when the group is created. Later edits to its children (whitespace stripping, reindenting) don't update it. The output filters (`output_format='python'`) print group values, so with `reindent=True` the Python snippet shows the *original* spacing inside groups. The port keeps the cached value and computes `str()` from the leaves, exactly like Python.
2. The grouping loops iterate over a *snapshot* of the child list and map positions back with a running offset. Tokens swallowed by a new group are still visited and can become the "previous token" of the next step. That is how `a.b.c` grows one flat `Identifier` instead of nesting. A cleaner loop would produce a different tree.

### Two kinds of type check

Python's `ttype in T.Name` matches `Name` and all its subtypes, but `ttype in (T.Name, T.String.Symbol)` (a tuple) matches only those exact types. sqlparse uses both forms, sometimes a few lines apart. Every call site in the port spells out which one it means (`is_a` for the subtree, `==` or `tt_any` for exact). Getting one wrong changes which tokens get grouped, and nothing short of a differential test would catch it.

## How it was verified

There were four layers. Each one found something the previous layers missed.

### 1. Upstream's own test suite, ported

All ten test files (3,816 lines of pytest) were ported to Rust integration tests. Four helper agents did this in parallel, each with a fixed brief: port faithfully, don't touch `src/`, and if a test fails, check what real Python returns before calling it a port bug.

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

The three ignored tests are the ones upstream marks `xfail`. Two still fail in Rust in exactly the way they fail in Python. The third (`test_issue484_comments_and_newlines`) actually passes in both Python 0.6.1 and Rust, so upstream's `xfail` marker is out of date.

What couldn't be ported directly: 13 cases in `test_format.py` that pass invalid option *values* (`keyword_case='foo'`, `reindent=2`, `indent_width='foo'`). Rust's typed options make those mistakes impossible to express, so they're listed in the file as not ported, with the reason. One `remove_quotes(None)` case was dropped for the same reason.

### 2. Differential testing against Python

Unit tests only check the inputs someone thought of. The differential harness (`tools/diff/`) runs Python sqlparse and the Rust port on the same inputs and compares 19 outputs per input: the token stream, `split()`, the full tree dump, names and aliases of every identifier and function, and `format()` under 15 option combinations.

| Corpus | Inputs | Comparisons | Mismatches |
|---|---:|---:|---:|
| Every string literal in upstream's tests, every `tests/files/*.sql`, 3,000 template-generated queries | 4,008 | 76,152 | 0 |
| Character-level fuzz: random strings weighted toward quotes, comment markers, `$`, brackets, digits, odd Unicode | 12,000 | 228,000 | 0 |

The first run had 3 mismatches, all from one input containing `²` (the Unicode issue above). Since that fix, every run, before and after every later change, has been zero.

The harness is the safety net for performance work: the lexer optimisations below were accepted only after all 304,152 comparisons still matched.

### 3. Drift audit

The coalmine `drift-canary` skill compared the Python public API with the Rust one, looking for breaking changes and untested surface. It found:

| Severity | Finding | Fix |
|---|---|---|
| HIGH | CLI `--encoding latin-1` was rejected outright, and `latin1` / `iso-8859-1` / `ascii` decoded as windows-1252. `encoding_rs` follows the WHATWG standard, which maps those names to windows-1252; Python doesn't. Bytes 0x80–0x9F came out as `€`, `Ÿ`, ... instead of control characters. | The CLI now resolves Python codec names itself: byte-for-byte latin-1, strict ascii, Python's cp1252 (which leaves five bytes undefined). Tested against Python's own decoding. |
| CRITICAL (contract) | Python lets callers raise or disable the grouping limits (`MAX_GROUPING_TOKENS = None`). The port had them as constants, so a script with more than 10,000 tokens in one list could not be parsed at all. | `Limits` on the `Lexer`, defaulting to Python's values, plus a hard recursion ceiling so `max_depth: None` can't overflow the stack (tested on a 1 MiB stack). |
| MEDIUM | The tree-editing methods (`group_tokens`, `insert_before`, ...) were crate-private, so users couldn't write custom filters the way Python users do. | Made public under Python's names, with Python's semantics documented. |
| - | 17 public functions had no test. | `tests/port_extras.rs`, with expected values taken from Python. |

A second pass, run on the finished code, diffed all 55 public Python names against the Rust source, visibility included. It found two more gaps: `token_not_matching` existed but was crate-private, and nothing public matched Python's `token_matching(funcs, idx)`, which searches *from* `idx` rather than after it (a test agent had worked around this by slicing by hand). Both are now public and tested. A `rot-canary` code-health scan in the same round found that `Node::match_regex` panicked on an invalid user pattern where Python raises `re.error`. It now returns a `Result` and compiles patterns lazily, as Python does.

Not changed, by design: there is no global mutable lexer (Python's `Lexer.get_default_instance().add_keywords(...)` changes parsing for the whole process; here you pass a `Lexer`), and the library takes strings, not file objects or bytes.

### 4. Doctests and a code-health scan

Every Rust example in the guide runs as a doctest. That caught a wrong example before it shipped: the guide claimed a `-- comment` after a semicolon stays with the previous statement, but sqlparse starts a new statement at the line break. The `rot-canary` scans found nothing in the test files; their one library finding, the `match_regex` panic, is covered above.

### Final count

**359 tests pass, 0 fail, 3 ignored (upstream xfails), plus 304,152 differential comparisons with zero mismatches.** `cargo clippy --all-targets` is clean.

## Performance

PERF_SECTION

## Differences from Python

Everything below is deliberate and documented in the guide:

- **Typed options.** Invalid option values are compile errors instead of runtime `SQLParseError`s.
- **No global lexer.** Custom keywords and rules go on a `Lexer` you pass to `parse_with` / `format_with` / `split_with`. This also makes concurrent use with different dialects safe.
- **Strings only.** No `parsestream(file)` and no `encoding=` argument in the library; read the file first. The CLI handles encodings.
- **Custom regex rules** use the `regex` crate, so no lookbehind.
- **Closed set of token types.** Python can invent new types at runtime (`T.Keyword.Foo`); here `TokenType` is an enum.
- **CLI output** is UTF-8 with `\n` line endings on every platform, and undecodable input is an error message rather than a traceback.

## What I'd flag before relying on this

- **Benchmarks come from one Windows laptop with other apps running.** The method controls for this (interleaving, best of several runs), and every speedup is a measured ratio, but treat the absolute times as one machine's numbers. They have not been reproduced on Linux or on another CPU.
- **Compatibility is measured against sqlparse 0.6.1 only.** Older versions differ (for example in the DoS limits and the PHP `$` escaping).
- **The fuzz corpus is broad, not exhaustive.** Zero mismatches on 16,008 inputs is strong evidence, not proof. Unicode input outside the fuzz alphabet is covered by the generated character tables, but case folding (`ſ` matching `S`) relies on Rust's simple case mapping agreeing with Python's.
- **Unicode tables are from Python 3.12 (Unicode 15.0).** A different Python version could classify a handful of new code points differently.
- **No Python bindings yet.** The Rust crate and the CLI are usable today; a PyO3 wrapper that Django could import is the obvious next step and has not been built or measured.
