# sqlparse-rs guide

If you know Python's sqlparse, the functions and options have the same names here and give the same output. Two things differ. Options have types, and there is no global lexer. [Coming from Python](#coming-from-python) has a table for moving code over.

## Install

It isn't on crates.io yet, so add it from GitHub.

```toml
[dependencies]
sqlparse-rs = { git = "https://github.com/HassanNadeem1122/sqlparse-rs" }
```

The library needs Rust 1.82 or newer and depends only on the `regex` crates.

The `sqlformat` command needs Rust 1.88 and the `cli` feature.

```sh
cargo install --locked --features cli --git https://github.com/HassanNadeem1122/sqlparse-rs
sqlformat --help
```

Python's sqlparse installs a script with the same name. If both are installed, the one that comes first on your `PATH` runs.

## Split a script into statements

```rust
let stmts = sqlparse_rs::split("select 1; select 2;\n-- done\nselect 3");
assert_eq!(stmts, ["select 1;", "select 2;", "-- done\nselect 3"]);
```

`split` keeps the text of each statement and trims both ends. A `--` comment on the same line as the semicolon stays with that statement. After a line break it belongs to the next one, which is why `-- done` opens the third statement here. Semicolons inside strings, comments, `BEGIN ... END` blocks and dollar-quoted bodies don't split.

You can drop the trailing semicolons:

```rust
let lexer = sqlparse_rs::Lexer::default_instance();
let stmts = sqlparse_rs::split_with(lexer, "select 1; select 2;", true);
assert_eq!(stmts, ["select 1", "select 2"]);
```

## Format SQL

```rust
use sqlparse_rs::{format, Case, FormatOptions};

let opts = FormatOptions {
    reindent: true,
    keyword_case: Some(Case::Upper),
    ..Default::default()
};
let out = format("select id, name from users where active = 1 order by name", &opts).unwrap();
assert_eq!(out, "SELECT id,\n       name\nFROM users\nWHERE active = 1\nORDER BY name");
```

`FormatOptions` fields match Python's keyword arguments:

| Field | Type | Effect |
|---|---|---|
| `keyword_case` | `Option<Case>` | `Upper`, `Lower` or `Capitalize` for keywords |
| `identifier_case` | `Option<Case>` | Same, for unquoted identifiers |
| `strip_comments` | `bool` | Remove comments but keep SQL hints (`/*+ ... */`) |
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

As in Python, `reindent` and `reindent_aligned` turn on `strip_whitespace`, and `indent_columns` turns on `reindent`.

## Parse and walk the tree

`parse` returns a list of `Statement`s. Each one owns its nodes, and you read them through `Node` handles, which are cheap to copy.

```rust
use sqlparse_rs::{Kind, TokenType};

let stmts = sqlparse_rs::parse("select u.name as n, count(*) from users u group by 1").unwrap();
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

There are two ways to compare token types, as in Python.

`ttype == TokenType::Keyword` is an exact match. `SELECT` is a `KeywordDML`, so it isn't equal to `Keyword`.

`ttype.is_a(TokenType::Keyword)` is Python's `ttype in T.Keyword`. It's true for `Keyword` and all its subtypes.

`node.match_(TokenType::Keyword, &["AS"])` works like Python's `Token.match`. The type has to be exact, and keywords are compared without case.

## Tokenize only

```rust
use sqlparse_rs::TokenType;

let toks = sqlparse_rs::tokenize("select 'a''b' -- hi");
assert_eq!(toks[0], (TokenType::KeywordDML, "select"));
assert_eq!(toks[2], (TokenType::StringSingle, "'a''b'"));
assert_eq!(toks[4], (TokenType::CommentSingle, "-- hi"));
```

## Custom keywords and lexer rules

In Python you change the global lexer. Here you make your own `Lexer` and pass it to the `*_with` functions, so threads don't get in each other's way.

```rust
use sqlparse_rs::{Lexer, TokenType};

let mut lexer = Lexer::new();
// Earlier tables win, so new keywords only fill gaps.
lexer.add_keywords([("BACON", TokenType::NameBuiltin), ("SPAM", TokenType::Keyword)]);
// Insert a regex rule at the same index you would use in Python's SQL_REGEX.
lexer.insert_regex(38, r"ZORDER\s+BY\b", TokenType::Keyword).unwrap();

let stmts = sqlparse_rs::parse_with(&lexer, "select * from foo zorder by bar").unwrap();
```

Rules ignore case. They are matched at the current position and can see the text before it, like Python's `pattern.match(text, pos)`, so `\b` and `^` work the same way. The syntax comes from the `regex` crate, which has no lookbehind or backreferences. A pattern that doesn't compile returns `SqlParseError::InvalidPattern`.

## Errors and limits

As in Python, SQL nested deeper than 100 levels returns an error, and so does a list of more than 10,000 tokens. This stops hostile input from using up your CPU.

```rust
let deep = "(".repeat(200) + &")".repeat(200);
assert!(matches!(sqlparse_rs::parse(&deep), Err(sqlparse_rs::SqlParseError::MaxDepth(100))));
```

In Python you change these limits with `grouping.MAX_GROUPING_DEPTH` and `MAX_GROUPING_TOKENS`. Here they are set on the `Lexer`.

```rust
use sqlparse_rs::{grouping::Limits, Lexer};

let mut lexer = Lexer::new();
lexer.set_limits(Limits { max_tokens: None, ..Limits::default() });
// A 15,000-column SELECT now parses instead of returning MaxTokens.
```

Even with `max_depth: None` there is a fixed limit of 500 levels. Past that you get `SqlParseError::Recursion`, with the message Python gives when it hits its own recursion limit ("Maximum recursion depth exceeded"). Python's limit depends on the operation. With the depth limit off it parses about 900 nested parentheses but can't reindent 400. The tests run the deepest accepted input through every filter on a 1 MiB stack, to check that it doesn't overflow.

`split` and plain `format` (no grouping options) never fail.

## Custom filters

You can build your own pipeline with `FilterStack`, like Python code that appends to `stack.preprocess`, `stack.stmtprocess` and `stack.postprocess`.

```rust
use sqlparse_rs::filters::{OutputFilter, OutputLanguage, StmtFilter, StripCommentsFilter, TokenFilter};
use sqlparse_rs::{Case, FilterStack, Lexer};

let mut stack = FilterStack::new();
stack.enable_grouping();
stack.add_preprocess(TokenFilter::KeywordCase(Case::Upper));
stack.add_stmtprocess(StmtFilter::StripComments(StripCommentsFilter));
stack.add_postprocess(OutputFilter::with_varname(OutputLanguage::Python, "q"));
stack.run(Lexer::default_instance(), "select 1 -- one\n", |stmt| {
    println!("{stmt}");
    Ok(())
}).unwrap();
```

To edit a tree, call `Statement::tree_mut()`. The `Tree` you get has Python's `TokenList` methods under the same names (`group_tokens`, `insert_before`, `insert_after`, `token_index`, `token_next_by`), and also `children`, `children_mut`, `set_value` and `set_ttype`.

They keep Python's quirks. `set_value` doesn't change `normalized`, and `set_ttype` doesn't update `is_keyword`. A group's `value` stays the same when its children change, though `to_string()` is always up to date.

## The `sqlformat` CLI

It takes the same flags as Python's `sqlformat` and reads them like argparse does, so `-rk upper`, `-o=out.sql` and shortened names like `--key` all work.

```sh
sqlformat -r -k upper query.sql          # reindent, upper-case keywords
sqlformat -a query.sql                   # aligned layout
sqlformat --strip-comments -s - < q.sql  # read stdin
sqlformat -r --in-place a.sql b.sql      # rewrite files
sqlformat --encoding gbk legacy.sql      # non-UTF-8 input
```

`--help` prints the same text as Python's. A usage error prints argparse's message and exits with 2. If a file can't be read, decoded or formatted, you get one `[ERROR]` line and exit code 1, and the other files still run. The tests replay 229 command lines recorded from Python's tool and compare the output, messages and exit codes.

`--in-place` and `-o` write to a temporary file next to the target and then rename it. If the write fails, the original is untouched. Python opens the target for writing first.

### Encodings

`--encoding` takes Python's codec names. Case doesn't matter, and `-`, `_` and spaces mean the same thing.

| Codecs | How they match Python |
|---|---|
| `utf-8`, `utf-8-sig`, `utf-16` and `utf-32` (with `-le` / `-be`), `latin-1`, `ascii` | Exact |
| 61 single-byte codecs: `cp1250` to `cp1258`, `cp437`, `cp850`, `cp866` and the other DOS pages, `iso8859-2` to `-16`, `koi8-r`, `koi8-u`, the `mac-*` family, `tis-620` and more | Exact. Their tables are generated from Python (`tools/gen_codecs.py`), and a test decodes and encodes every byte of every codec against Python's answers. |
| `gbk`, `gb2312`, `gb18030`, `big5`, `shift_jis`, `euc_jp`, `euc_kr`, `iso2022_jp` | Close. These use `encoding_rs`, which follows the WHATWG tables. A few characters map differently, and it accepts some bytes that Python rejects. |
| EBCDIC pages, `cp932` / `cp949` / `cp950`, `utf-7` and other rare codecs | Not supported: `[ERROR] ... unsupported encoding` |

### Differences from the Python tool

- Output always uses `\n` line endings. Python's text mode writes `\r\n` on Windows.
- Stdout is always UTF-8. Python writes in the console's code page, which mangles non-ASCII text on a default Windows console.
- Where Python ends in a traceback (unknown encoding, undecodable input, unencodable output), the tool prints one `[ERROR]` line and exits with 1.
- `--version` prints this crate's version, not 0.6.1.
- With `-r`, an `--indent_width` above 10,000 is refused. Python keeps going until memory runs out.
- `utf-16` and `utf-32` output is always little-endian with a byte-order mark.

## Coming from Python

| Python | Rust |
|---|---|
| `sqlparse.split(sql)` | `sqlparse_rs::split(sql)` |
| `sqlparse.split(sql, strip_semicolon=True)` | `sqlparse_rs::split_with(Lexer::default_instance(), sql, true)` |
| `sqlparse.format(sql, reindent=True)` | `sqlparse_rs::format(sql, &FormatOptions { reindent: true, ..Default::default() })?` |
| `sqlparse.parse(sql)` | `sqlparse_rs::parse(sql)?` |
| `sqlparse.parsestream(fp)` | read the file to a `String`, then `parse` |
| `sqlparse.lexer.tokenize(sql)` | `sqlparse_rs::tokenize(sql)` |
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

Python checks option values when you call it, so `keyword_case='foo'` raises. In Rust most of those mistakes don't compile. The remaining runtime checks (`indent_width: Some(0)`, `truncate_strings: Some(1)`, `right_margin` below 10) return `SqlParseError::InvalidOption` with Python's message.
