# sqlparse-rs guide

This guide covers installing the crate and the `sqlformat` CLI, the four core operations (split, format, parse, tokenize), how to customise the lexer, and how Python sqlparse code maps onto the Rust API.

If you already know Python sqlparse: the function names, option names and output are the same. The main differences are typed options and an explicit lexer object instead of a global singleton. See [Coming from Python](#coming-from-python).

## Install

The crate is not on crates.io yet. Add it from GitHub:

```toml
[dependencies]
sqlparse = { git = "https://github.com/HassanNadeem1122/sqlparse-rs", package = "sqlparse-rs" }
```

Install the CLI:

```sh
cargo install --git https://github.com/HassanNadeem1122/sqlparse-rs
sqlformat --help
```

You need Rust 1.82 or newer.

## Split a script into statements

```rust
let stmts = sqlparse::split("select 1; select 2;\n-- done\nselect 3");
assert_eq!(stmts, ["select 1;", "select 2;", "-- done\nselect 3"]);
```

`split` keeps each statement's text as written, trimmed at both ends. Spaces and a same-line `--` comment after a semicolon stay with that statement; a line break starts the next one, which is why `-- done` opens the third statement. Semicolons inside strings, comments, `BEGIN ... END` blocks and dollar-quoted bodies do not split. To drop trailing semicolons:

```rust
let lexer = sqlparse::Lexer::default_instance();
let stmts = sqlparse::split_with(lexer, "select 1; select 2;", true);
assert_eq!(stmts, ["select 1", "select 2"]);
```

## Format SQL

```rust
use sqlparse::{format, Case, FormatOptions};

let opts = FormatOptions {
    reindent: true,
    keyword_case: Some(Case::Upper),
    ..Default::default()
};
let out = format("select id, name from users where active = 1 order by name", &opts)?;
assert_eq!(out, "SELECT id,\n       name\nFROM users\nWHERE active = 1\nORDER BY name");
# Ok::<(), sqlparse::SqlParseError>(())
```

`FormatOptions` fields match Python's keyword arguments:

| Field | Type | Effect |
|---|---|---|
| `keyword_case` | `Option<Case>` | `Upper`, `Lower` or `Capitalize` for keywords |
| `identifier_case` | `Option<Case>` | Same, for unquoted identifiers |
| `strip_comments` | `bool` | Remove comments; SQL hints (`/*+ ... */`) stay |
| `strip_whitespace` | `bool` | Collapse runs of whitespace |
| `use_space_around_operators` | `bool` | `a+b` becomes `a + b` |
| `reindent` | `bool` | One clause per line, aligned column lists |
| `reindent_aligned` | `bool` | Right-align clause keywords in a column |
| `indent_width` | `Option<usize>` | Spaces per level (default 2) |
| `indent_tabs` | `bool` | Indent with tabs |
| `indent_after_first` | `bool` | Indent everything after the first line |
| `indent_columns` | `bool` | Indent columns by `indent_width` instead of keyword length |
| `wrap_after` | `usize` | Wrap column lists after this many characters (0 = off) |
| `comma_first` | `bool` | Put line breaks before commas |
| `compact` | `bool` | Fewer line breaks in `CASE` |
| `truncate_strings` | `Option<usize>` | Shorten long string literals (must be > 1) |
| `truncate_char` | `Option<String>` | Suffix for truncated strings (default `[...]`) |
| `output_format` | `Option<OutputLanguage>` | Wrap the SQL in a `Python` or `Php` string assignment |
| `right_margin` | `Option<usize>` | Accepted, but returns `SqlParseError::NotImplemented`, as Python raises `NotImplementedError` |

`reindent` and `reindent_aligned` turn on `strip_whitespace`; `indent_columns` turns on `reindent`. Same as Python.

## Parse and walk the tree

`parse` returns one `Statement` per statement. Each statement owns an arena of nodes; you look at them through `Node` handles, which are cheap to copy.

```rust
use sqlparse::{Kind, TokenType};

let stmts = sqlparse::parse("select u.name as n, count(*) from users u group by 1")?;
let stmt = &stmts[0];
assert_eq!(stmt.get_type(), "SELECT");

// Top-level tokens, like Python's stmt.tokens
let tokens = stmt.tokens();
let columns = tokens.iter().find(|t| t.kind() == Kind::IdentifierList).unwrap();

for col in columns.get_identifiers() {
    println!("{:<20} real={:?} alias={:?}", col.to_string(), col.get_real_name(), col.get_alias());
}
// u.name as n          real=Some("name") alias=Some("n")
// count(*)             real=Some("count") alias=None

// Leaves only:
let keywords: Vec<_> = stmt
    .flatten()
    .filter(|t| t.ttype().is_some_and(|tt| tt.is_a(TokenType::Keyword)))
    .map(|t| t.normalized().to_string())
    .collect();
assert_eq!(keywords, ["SELECT", "AS", "FROM", "GROUP BY"]);
# Ok::<(), sqlparse::SqlParseError>(())
```

To see the whole tree, print `stmt.pprint_tree()`. The format is the same as Python's `_pprint_tree()`:

```text
|- 0 DML 'select'
|- 1 Whitespace ' '
|- 2 IdentifierList 'u.name...'
|  |- 0 Identifier 'u.name...'
...
```

### Two kinds of type check

Python sqlparse compares token types in two ways, and so does this crate:

- `ttype == TokenType::Keyword` is an exact match. `SELECT` is `KeywordDML`, so it is *not* equal to `Keyword`.
- `ttype.is_a(TokenType::Keyword)` is Python's `ttype in T.Keyword`: true for `Keyword` and every subtype.

`node.match_(TokenType::Keyword, &["AS"])` follows Python's `Token.match`: exact type, case-insensitive value for keywords.

## Tokenize only

```rust
use sqlparse::TokenType;

let toks = sqlparse::tokenize("select 'a''b' -- hi");
assert_eq!(toks[0], (TokenType::KeywordDML, "select"));
assert_eq!(toks[2], (TokenType::StringSingle, "'a''b'"));
assert_eq!(toks[4], (TokenType::CommentSingle, "-- hi"));
```

## Custom keywords and lexer rules

Python sqlparse lets you change the global lexer. Here you build your own `Lexer` and pass it to the `*_with` functions, which keeps parsing thread-safe.

```rust
use sqlparse::{Lexer, TokenType};

let mut lexer = Lexer::new();
// Earlier tables win, so new keywords only fill gaps.
lexer.add_keywords([("BACON", TokenType::NameBuiltin), ("SPAM", TokenType::Keyword)]);
// Insert a regex rule at the same index you would use in Python's SQL_REGEX.
lexer.insert_regex(38, r"ZORDER\s+BY\b", TokenType::Keyword).unwrap();

let stmts = sqlparse::parse_with(&lexer, "select * from foo zorder by bar")?;
# Ok::<(), sqlparse::SqlParseError>(())
```

Regex rules are anchored at the current position and case-insensitive, like Python's. They use the `regex` crate, so lookbehind is not available.

## Errors and limits

The grouping engine has the same denial-of-service guards as Python: nesting deeper than 100 levels, or more than 10,000 tokens in one list, returns an error instead of running away.

```rust
let deep = "(".repeat(200) + &")".repeat(200);
assert!(matches!(sqlparse::parse(&deep), Err(sqlparse::SqlParseError::MaxDepth(100))));
```

Python lets you raise or switch off these limits by assigning `grouping.MAX_GROUPING_DEPTH` and `MAX_GROUPING_TOKENS`. Here they live on the `Lexer`:

```rust
use sqlparse::{grouping::Limits, Lexer};

let mut lexer = Lexer::new();
lexer.set_limits(Limits { max_tokens: None, ..Limits::default() });
// A 15,000-column SELECT now parses instead of returning MaxTokens.
```

With `max_depth: None`, a hard recursion ceiling of 500 levels still applies and returns `SqlParseError::Recursion` ("Maximum recursion depth exceeded", Python's message for the same case). A test runs this on a 1 MiB stack to make sure deep input fails cleanly instead of overflowing.

`split` and plain `format` (no grouping options) never fail.

## Custom filters

`FilterStack` is public, so you can build your own pipeline the way Python code appends to `stack.preprocess`, `stack.stmtprocess` and `stack.postprocess`:

```rust
use sqlparse::filters::{OutputFilter, OutputLanguage, StmtFilter, StripCommentsFilter, TokenFilter};
use sqlparse::{Case, FilterStack, Lexer};

let mut stack = FilterStack::new();
stack.enable_grouping();
stack.add_preprocess(TokenFilter::KeywordCase(Case::Upper));
stack.add_stmtprocess(StmtFilter::StripComments(StripCommentsFilter));
stack.add_postprocess(OutputFilter::with_varname(OutputLanguage::Python, "q"));
stack.run(Lexer::default_instance(), "select 1 -- one\n", |stmt| {
    println!("{stmt}");
    Ok(())
})?;
# Ok::<(), sqlparse::SqlParseError>(())
```

To edit trees yourself, `Statement::tree_mut()` gives you the arena. `Tree` has the Python `TokenList` editing methods under the same names: `group_tokens`, `insert_before`, `insert_after`, `token_index`, `token_next_by`, plus `children` / `children_mut`, `set_value` and `set_ttype`. They keep Python's quirks: `set_value` does not change `normalized`, `set_ttype` does not recompute `is_keyword`, and a group's cached `value` is not refreshed when its children change (`to_string()` always is).

## The `sqlformat` CLI

Same flags as Python's `sqlformat`:

```sh
sqlformat -r -k upper query.sql          # reindent, upper-case keywords
sqlformat -a query.sql                   # aligned layout
sqlformat --strip-comments -s - < q.sql  # read stdin
sqlformat -r --in-place a.sql b.sql      # rewrite files
sqlformat --encoding gbk legacy.sql      # non-UTF-8 input
```

Exit codes: 0 on success, 1 when a file fails (bad input, unreadable file, invalid option value), 2 for usage errors. A formatting error never truncates the output file, because formatting happens before the file is opened.

`--encoding` takes Python codec names (`utf-8`, `utf-8-sig`, `latin-1`, `ascii`, `cp1252`, `cp1251`, `gbk`, `shift_jis`, ...). Python's spelling rules apply: case doesn't matter, and `-`, `_` and spaces are interchangeable. `latin-1` maps each byte to the code point of the same value and `ascii` rejects bytes above 0x7F, as in Python. (The WHATWG rules most Rust encoding libraries follow treat both as windows-1252. An early build of this port did too, until the drift audit caught it.)

Deliberate differences from the Python tool:

- Output always uses `\n` line endings. Python's text mode writes `\r\n` on Windows.
- Stdout is always UTF-8. Python writes in the console's code page, which mangles non-ASCII text on a default Windows console.
- Undecodable input or an unknown codec is reported as `[ERROR] Failed to read ...` with exit code 1. Python crashes with a `UnicodeDecodeError` or `LookupError` traceback.

## Coming from Python

| Python | Rust |
|---|---|
| `sqlparse.split(sql)` | `sqlparse::split(sql)` |
| `sqlparse.split(sql, strip_semicolon=True)` | `sqlparse::split_with(Lexer::default_instance(), sql, true)` |
| `sqlparse.format(sql, reindent=True)` | `sqlparse::format(sql, &FormatOptions { reindent: true, ..Default::default() })?` |
| `sqlparse.parse(sql)` | `sqlparse::parse(sql)?` |
| `sqlparse.parsestream(fp)` | read the file to a `String`, then `parse` |
| `sqlparse.lexer.tokenize(sql)` | `sqlparse::tokenize(sql)` |
| `stmt.tokens` | `stmt.tokens()` |
| `tok.tokens[2]` | `tok.tokens()[2]` or `tok.get(2)` |
| `tok.tokens[-1]` | `tok.get(-1)` |
| `str(tok)` | `tok.to_string()` |
| `tok.value` | `tok.value()` |
| `tok.ttype` | `tok.ttype()` (`None` for groups) |
| `isinstance(tok, sql.Identifier)` | `tok.kind() == Kind::Identifier` |
| `isinstance(tok, sql.TokenList)` | `tok.is_group()` |
| `tok.ttype in T.Keyword` | `tok.ttype().is_some_and(\|t\| t.is_a(TokenType::Keyword))` |
| `tok.match(T.Keyword, 'AS')` | `tok.match_(TokenType::Keyword, &["AS"])` |
| `tlist.token_next(idx)` | `tlist.token_next(idx, true, false)` (returns `Option`, not `(None, None)`) |
| `tlist.token_next_by(i=sql.Where)` | `tlist.token_next_by_kind(&[Kind::Where])` |
| `tlist.token_next_by(t=T.Name)` | `tlist.token_next_by_type(TokenType::Name)` |
| `tlist.token_next_by(m=(T.Keyword, 'FROM'))` | `tlist.token_next_by_match(TokenType::Keyword, &["FROM"])` |
| `tlist.token_matching(f, idx)` | `tlist.token_matching(idx, f)` (search includes `idx`) |
| `tlist.token_not_matching(f, idx)` | `tlist.token_not_matching(idx, f)` |
| `ident.get_real_name()` etc. | same names, return `Option<String>` |
| `stmt._pprint_tree()` | `print!("{}", stmt.pprint_tree())` |
| `Lexer.get_default_instance().add_keywords(d)` | `let mut lx = Lexer::new(); lx.add_keywords(...)`, then `parse_with(&lx, ..)` |
| `grouping.MAX_GROUPING_TOKENS = None` | `lx.set_limits(Limits { max_tokens: None, ..Limits::default() })` |
| `stack.stmtprocess.append(f)` | `stack.add_stmtprocess(f)` |
| `tlist.group_tokens(cls, start, end)` | `tree.group_tokens(list, Kind::X, start, end, true, false)` |
| `SQLParseError` | `SqlParseError` |

Python validates option *values* at runtime (`keyword_case='foo'` raises). In Rust most of those mistakes do not compile. The remaining runtime checks (`indent_width: Some(0)`, `truncate_strings: Some(1)`, `right_margin` below 10) return `SqlParseError::InvalidOption` with Python's message.
