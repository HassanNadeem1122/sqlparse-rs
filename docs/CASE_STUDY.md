# Case study: porting python-sqlparse to Rust

## Why this library

[python-sqlparse](https://github.com/andialbrecht/sqlparse) splits, parses and formats SQL without checking that it's valid. It has about 4,000 GitHub stars, and PyPI served it 128 million times in the month before this port (pypistats.org, December 2026). Django depends on it. `prepare_sql_script` uses it to split scripts and strip comments, and the test runner uses it to print readable queries for `--debug-sql`.

The project started in 2009. In November 2026 its author [ended maintenance](https://github.com/andialbrecht/sqlparse/discussions/945) and made 0.6.1 the last release. That's handy for a port, since the target no longer moves.

It is also slow. At every character it tries a list of about 50 regular expressions, then it makes 25 passes over the tokens to group them. On the laptop used here it splits about 245,000 characters per second and parses about 82,000, measured on the 500 INSERT file below.

With 4,398 lines of library code and 3,816 lines of tests, it was small enough to port in full.

## Goal

The port should give exactly what sqlparse 0.6.1 (git `7d5bbe3`) gives, including its bugs. Someone who switches shouldn't see their migration files change. So when Python does something odd, the port does it too, and a comment says why.

## What was built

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

The Rust is longer mostly because of the lexer, described next. Python also picks methods by name at runtime (`getattr(self, '_process_' + name)`), and in Rust each of those becomes a `match`.

An AI agent, Claude Code, wrote the code. Nobody read each line as it was typed, so the tests have to carry the argument. That's why most of this document is about them.

## Design decisions

### A lexer without regexes

The obvious approach is to give the same patterns to Rust's `regex` crate. That doesn't work, because sqlparse uses lookbehind and lookahead (`(?<![\w"$])`, `(?=\s*\.(?!\d))`) and `regex` supports neither. `fancy-regex` does, but it gets there by backtracking, which is the cost the port was trying to avoid. No `fancy-regex` version was built or timed, so that was a judgement call.

Each of the 50 rules became a small hand-written matcher. The hard part was matching what Python's backtracking engine returns, which isn't always what the pattern seems to say.

- `123abc` becomes `12` (an integer) and `3abc` (a name). The rule is `(?![_A-ZÀ-Ü])-?\d+(?![_A-ZÀ-Ü])`. When a letter follows the number, the engine gives back one digit. The lookahead then sees a digit and passes.
- `1.5a` becomes `1.` and `5a` for the same reason.
- `'a''` is an unterminated string that ends in a doubled quote. It becomes `'a'` and `'`. The regex reads `''` as an escaped quote, runs out of text, backs up, and closes on the first quote of the pair.
- `(""|".*?[^\\]")` can never match. It only runs after the rule before it has failed, which means there is no closing quote, and every branch needs one. It stays as a no-op because people insert custom rules by index.

Backtracking naively would make the string rules quadratic. But `'(''|\\'|[^'])*'` matches exactly when there is another quote somewhere later in the text. So the port works out the position of the last quote once, and then a single forward pass gives Python's answer.

### Asking Python about Unicode

`\w`, `\d` and `\s` in Python don't mean the same as `is_alphanumeric`, `is_numeric` and `is_whitespace` in Rust. The first comparison run caught this with `²`. Rust calls it numeric, so the port read it as a number. Python's `\d` only matches Unicode category Nd, so to Python it's part of a name. Python also counts U+001C to U+001F as whitespace and Rust doesn't.

`tools/gen_unicode.py` asks Python's `re` module about every code point and writes the answers out as tables. There are 63 ranges for `\d`, 744 for `\w` and 8 for `\s`, and the lexer does a binary search on them.

Two bugs in the first published version had the same cause and got the same fix. They are described [below](#after-the-first-published-version).

### An arena, and Python's stale data

sqlparse's tree is made of mutable objects with parent pointers, and it is rewritten in place. In Rust, all the nodes of a statement live in one `Vec` and refer to each other by index. That lets the grouping passes move children between lists without a fight with the borrow checker. A `Node` handle gives read access under Python's method names.

Two things in Python look like bugs but had to stay, because the formatted output depends on them.

1. A group's `value` is computed once, when the group is made. If its children change later, `value` doesn't. The output filters (`output_format='python'`) print that value, so with `reindent=True` the Python snippet still has the original spacing inside groups.
2. The grouping loops walk over a copy of the child list and work out positions with a running offset. Tokens that were just swallowed by a new group are still visited, and can count as the "previous token" for the next step. A tidier loop could group different tokens.

### Two kinds of type check

In Python, `ttype in T.Name` matches `Name` and all its subtypes. `ttype in (T.Name, T.String.Symbol)` has a tuple on the right and matches only those exact types. sqlparse uses both, sometimes a few lines apart, and mixing them up changes which tokens get grouped. Every call in the port says which one it means, with `is_a` for the first and `==` or `tt_any` for the second.

## How it was tested

### Upstream's own tests

Upstream has 325 test functions in ten files. That's 3,769 lines of pytest, or 3,816 with `conftest.py`. Four AI agents ported them in parallel with the same instructions. They were to port faithfully, leave `src/` alone, and check what real Python returns before calling a failure a bug in the port.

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

The two merged CLI tests exist because upstream has two entry points, `cli.main()` and `python -m sqlparse.cli`, and here there is one binary. The four dropped tests pass values like `keyword_case='foo'`, which Rust's typed options can't express. Nine more cases like that inside ported tests are marked in the files.

Two ported tests are ignored. Upstream marks them `xfail`, and they fail in Rust the same way they fail in Python. A third `xfail` passes in both, so it runs. Tests that relied on Python features were adapted and say so. They use a private `Lexer` in place of the global one, and strings in place of streams.

All of these passed on their first run, which means less than it sounds. The port was written from the same source the tests exercise. A later review also found that several upstream tests can't fail, because they check that `"SELECT"` appears in output whose input already had it. Those now compare against Python's exact output.

### Comparing with Python

The scripts in `tools/diff/` run both versions on the same input and compare 34 things. Those are the tokens, the split, the full tree, the names and aliases, and `format()` under 30 combinations of options.

| Corpus | Inputs | Comparisons | Differences |
|---|---:|---:|---:|
| Every string literal in upstream's tests, every `tests/files/*.sql`, 3,000 template-generated queries | 4,008 | 136,272 | 0 |
| Random strings weighted toward quotes, comment markers, `$`, brackets, digits and awkward Unicode | 12,000 | 408,000 | 0 |
| Real SQL: [sqlfluff](https://github.com/sqlfluff/sqlfluff)'s test fixtures for 28 dialects, 18,130 statements (commit `89191c3`) | 2,513 | 85,442 | 0 |

The zeros are from after the bugs were fixed. The comparison found one before the first published version and three after it.

### Random input without Python

`tests/invariants.rs` runs about 20,000 random strings, with arbitrary Unicode, and checks things that should always hold. The tokens add up to the input. `parse` loses no text. `split` returns trimmed statements that aren't empty. `format` never panics under ten sets of options, and only fails when it hits a limit. It also formats the deepest nesting allowed on a 1 MiB stack, which is what the main thread gets on Windows.

### Reviews

There were two rounds of review, using the coalmine audit skills. The second round also had four agents working in parallel, one of them told to read the repo as a skeptical Rust engineer deciding whether to hire its author.

The first round came before release and found four problems. The CLI rejected `--encoding latin-1` and decoded `latin1` and `ascii` as windows-1252. The grouping limits were constants, though Python lets you raise them. The methods for editing the tree were private. And `match_regex` panicked on an invalid pattern.

## After the first published version

The first published version (commit `77ea697`) claimed "byte for byte" compatibility, based on 304,152 comparisons without a difference. A second round of testing used new inputs and new options, and showed the claim was too strong.

It found three more bugs, all in how letters change case.

| Input | Python | First release | Cause |
|---|---|---|---|
| `identifier_case="capitalize"` on a name starting with `ß` | `Ss...` | `SS...` | `str.capitalize()` titlecases the first letter. The port uppercased it. 135 code points differ. |
| The same option on `ΟΔΟΣ` | `Οδος` | `Οδοσ` | Lowercasing has a rule for a final sigma. The port lowercased one character at a time. |
| `1İx`, `@İname` | one token | two tokens | Python's regex engine folds `İ` (U+0130) to `i`, so it counts as a letter in `[A-Z]`. Rust's lowercase of `İ` is two characters, and the port's folding gave up on it. |

That version's own notes said that case folding "relies on Rust's simple case mapping agreeing with Python's". It didn't agree, for one letter out of 1.1 million code points. Now `tools/gen_unicode.py` asks Python for every titlecase exception, and unit tests check the folding rules against Python for every code point. The first round missed all this because none of its 15 option sets used `capitalize` on identifiers, and its random alphabet had no `İ`.

The reviewers found more.

- Deeply nested `BEGIN ... END` blocks reached three passes that had no depth guard. With the token limit off, hostile input could overflow the stack. They now stop with Python's errors, and switch from the depth error to the recursion error at the same nesting as Python does in a plain script (990 levels).
- Custom lexer rules were matched against a slice of the text, so a rule starting with `\b` or `^` behaved differently from Python's `pattern.match(text, pos)`.
- Methods that edit the tree panicked on an out-of-range index, where Python clamps it.
- `format` kept every token of the input in memory. Python works one statement at a time. On a 32 MB file the port peaked at 862 MB, and now it peaks at 69 MB.
- The `sqlformat` command had 19 bugs of its own. Old encodings were decoded with web tables instead of Python's. An option could swallow the flag after it. A non-Unicode filename, a closed pipe or a huge `--indent_width` could crash it. It now reads arguments the way argparse does, takes its single-byte codec tables from Python, and is tested against 229 command lines recorded from Python's tool.
- The README didn't mention that upstream had ended, or that an unrelated `sqlparse` crate exists. The library also pulled in the CLI's encoding dependency by default.
- Some numbers in the README couldn't be reproduced with its own commands.

The benchmarks were redone as well. Early runs reported a median of 83x, because they timed Python in one long process on a laptop on battery, and Windows slows such a process to about half speed. That number was never published and those runs weren't kept. The table that was published (24x to 43x) came from the same laptop on battery and varied a lot between runs. The [method](#method) section describes how it's measured now.

### A crash on Alpine Linux

One more bug turned up after release. Those same `BEGIN ... END` blocks, about a thousand deep, still overflowed the stack of a thread with 128 KiB. That's what Alpine Linux gives a thread, and the older tests all ran on 1 MiB. The whole process went down, which for a web server means every request in it. The walk over nested blocks is now a loop. [stress.py](../python/tests/stress.py) tries 53 awkward shapes of SQL on a 128 KiB stack, and all 795 calls come back.

### Final count

415 tests pass and 2 are ignored. 317 come from upstream and 98 were written for this port:

- 32 for parts of the API that upstream doesn't test
- 11 on random input and deep nesting
- 22 for the command on any one operating system, plus two that only run on Windows or only on Unix
- 19 unit tests
- 13 doctests
- 1 for `right_margin`

The comparison with Python stands at 629,714 with no differences. CI runs the tests on Linux, Windows and macOS and repeats the comparison on a smaller set. It also checks that the generated tables are current, and looks at licences and security advisories.

## Performance

| Operation on 500 INSERTs | Python | Rust | Speedup | Spread over 5 passes |
|---|---:|---:|---:|---:|
| tokenize | 219.0 ms | 4.0 ms | 54x | 51x to 57x |
| split | 284.1 ms | 8.8 ms | 34x | 26x to 40x |
| parse | 850.8 ms | 23.5 ms | 35x | 32x to 41x |
| format | 301.7 ms | 7.9 ms | 38x | 32x to 43x |
| format_reindent | 973.2 ms | 28.1 ms | 35x | 29x to 39x |

By input, each the median of 5 paired runs:

| Input | tokenize | split | parse | format | format_reindent |
|---|---:|---:|---:|---:|---:|
| One short query (68 chars) | 52x | 36x | 39x | 33x | 38x |
| Stored procedure (3,065 chars) | 51x | 36x | 43x | 32x | 41x |
| Large SELECT (9,434 chars) | 51x | 28x | 33x | 28x | 30x |
| 500 INSERTs (69,531 chars) | 54x | 34x | 35x | 38x | 35x |
| 400 mixed statements (123,571 chars) | 49x | 32x | 27x | 35x | 30x |
| 4,000 INSERTs (563,173 chars) | 54x | 41x | 49x | 38x | 56x |

Across these 30 cells the port is 27 to 56 times faster, with a median of 37. [BENCHMARKS.md](BENCHMARKS.md) has all 55 rows with times and spread, and [bench_results.json](bench_results.json) has every sample.

The same files on a [Linux server](BENCHMARKS.md#linux-server) gave 29 to 51 times, with a median of 35. That run used newer code and a newer compiler.

The largest file does best because Python slows down on it. Going from 500 to 4,000 INSERTs is 8.1 times the text. Python took 11.3 times as long to parse it and 12.9 times as long to reindent it, while Rust took 9.0 and 8.0. Nobody looked into why.

### Method

The laptop has an 11th Gen Intel Core i7-1185G7 at 3.00GHz and runs Windows 11, on mains power, with Python 3.12.10 and rustc 1.100.1. Each run takes a Python sample and then a Rust sample of the same length. Each sample gets a fresh process, which warms up first and opts out of Windows power throttling. The result is the median ratio of 5 runs.

Earlier versions of the script made Rust look better than it is, and they were caught just before anything was published. One timed Python in a single long process and gave the 83x above. Another gave Rust samples of 0.3 seconds against several seconds for Python. The clue was that Python seemed to parse 500 statements no faster than 1,000.

### Memory

The first published version read all the tokens before it processed any statement. Formatting a 32 MB file of INSERTs peaked at 862 MB (commit `77ea697`, measured with `tools/bench/peak_memory.py`). Statements are now built, formatted and freed one at a time, like Python's generators do. The same file peaks at 69 MB, and the input and output are about 32 MB each. `parse` still returns every statement, so its memory grows with the input.

### Hostile input

These come from upstream's denial-of-service tests. When Python rejects one, Rust rejects it with the same message.

| Input | Slowest speedup | Fastest speedup |
|---|---:|---:|
| 1,000 nested parentheses | 15x (format_reindent) | 85x (tokenize) |
| 400 nested CASEs | 13x (format_reindent) | 54x (tokenize) |
| 20,000 unclosed quotes | 68x (split) | 237x (tokenize) |
| 15,000 columns | 35x (split) | 51x (tokenize) |
| 1,000 tuples in an IN list | 9x (format_reindent) | 74x (tokenize) |

The weakest result is reindenting `WHERE (a, b) IN ((1, 2), (2, 4), ...)`. Each tuple puts its second value on a new line, indented a bit further than the one before. So 1,000 tuples come out as 3.6 MB, nearly all of it spaces, and the output grows with the square of the list. Python prints the same, so that can't change. The default limit of 10,000 tokens stops it before 2,000 tuples.

An earlier version of this page blamed something else. It said the list stays on one line and gets measured again for every tuple. That's true for tuples inside a function call, like `f((1, 2), (2, 4), ...)`, and it was slow there. Both are faster since the table above was made. On the same laptop, the time in milliseconds went like this.

| 1,000 tuples | Before | After |
|---|---:|---:|
| in an `IN` list | 69.8 | 33.0 |
| in a function call | 154.7 | 13.4 |

These are medians of 9 runs, old and new in turns. The laptop was slower that day than when the table was made, so only compare them with each other. The filter now remembers how wide a line is up to the group it's working on, and how long its own indents are. The output didn't change in 931,513 comparisons with Python's saved results. 6,000 deeply nested queries also came out the same from the old and the new version, each under 38 sets of options.

### What made the lexer faster

At first the lexer tried all 50 rules at every position. Now each rule checks the first byte before doing any work, and keyword lookup uses a simpler hash. Commits `ef44a7f` and `dd7d698` are before and after. Run alternately on `huge_select.sql`, they took 2.7 ms and 0.8 ms. That was on battery and hasn't been measured again.

## Differences from Python

These are on purpose.

- Options have types, so most invalid values don't compile. In Python they raise `SQLParseError`.
- There is no global lexer. Custom keywords and rules go on a `Lexer` that you pass to `parse_with`, `format_with` or `split_with`. Threads can use different ones safely.
- The library only takes strings. There's no `parsestream(file)` and no `encoding=`. The command handles encodings.
- Custom regex rules use the `regex` crate's syntax, which has no lookbehind or backreferences.
- Python can invent token types at runtime (`T.Keyword.Foo`). Here `TokenType` is an enum.
- Python's deepest nesting depends on the interpreter's recursion limit and on the operation. With the depth limit off, Python 3.12 parses about 900 nested parentheses but can't reindent 400. The port accepts 500 for everything. It also formats a chain of 1,000 `BETWEEN`s, which Python refuses.
- The command always writes UTF-8 with `\n` line endings. Input it can't decode gives an error message instead of a traceback, and `--version` prints this crate's version.

## Limits of this evidence

- Finding no difference doesn't prove there is none. The first published version made that mistake. 18,521 inputs is a small sample of all SQL, the random strings use a fixed alphabet, and there are thousands of option combinations but only 30 were compared.
- Upper and lower case follow the Rust compiler's Unicode tables. Python 3.12 has Unicode 15.0 and other versions have others, so Python's own output varies too. Letters that gained a case pair later, such as `ɤ` (U+0264) in Unicode 16, come out differently under `identifier_case`. The lexer's `\w`, `\d` and titlecase tables are fixed at Python 3.12's.
- Everything was compared with sqlparse 0.6.1 on Python 3.12 only.
- The command's encodings are exact only for the codecs listed in the guide. The East Asian ones use WHATWG tables, which differ from Python's for a few characters.
- The API copies Python's method names, boolean arguments and lists. A design that started from Rust would use spans instead of a `String` per token, and would keep the grouping passes private.
- The benchmarks come from two machines, a Windows laptop and a Linux server at GitHub. Nothing was timed on a Mac or on an ARM processor.
- The [Python bindings](../python/README.md) came after this study and have their own tests. They cover `parse`, `split` and `format`, and Django's test suite passes on them. `parse` turns the tree into Python objects, which costs some of the speed.
