//! SQL lexer.
//!
//! Python sqlparse tokenizes with an ordered list of regular expressions,
//! tried one after another at every position (`SQL_REGEX` in
//! `keywords.py`). This port keeps that list and its order, but each
//! built-in rule is a small hand-written matcher instead of a regex. Every
//! matcher reproduces the exact result of Python's backtracking engine for
//! its pattern, including the odd corners (`123abc` lexes as `12` + `3abc`,
//! because `\d+(?![_A-Z])` backtracks one digit).
//!
//! Positions are byte offsets into a `&str`; all classification is done on
//! decoded `char`s, so multi-byte input behaves like Python's code points.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::LazyLock;

use crate::error::SqlParseError;
use crate::grouping::Limits;
use crate::keywords_data;
use crate::tokens::TokenType;
use crate::unicode_data;

// ---------------------------------------------------------------------------
// Character classes (Python `re` with IGNORECASE | UNICODE)
// ---------------------------------------------------------------------------

/// Binary search in a sorted table of inclusive ranges.
fn in_ranges(c: char, table: &[(char, char)]) -> bool {
    table
        .binary_search_by(|&(lo, hi)| {
            if c < lo {
                std::cmp::Ordering::Greater
            } else if c > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Python `\w`. Non-ASCII uses a table generated from Python's `re`.
#[inline]
pub(crate) fn is_word(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || c == '_'
    } else {
        in_ranges(c, unicode_data::WORD_RANGES)
    }
}

/// Python `\s` (same set as `str.isspace()`, which includes U+001C..U+001F).
#[inline]
pub(crate) fn is_space(c: char) -> bool {
    if c.is_ascii() {
        matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c' | '\x1c'..='\x1f')
    } else {
        in_ranges(c, unicode_data::SPACE_RANGES)
    }
}

/// Python `\d`: decimal digits (Unicode category Nd).
#[inline]
pub(crate) fn is_digit(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_digit()
    } else {
        in_ranges(c, unicode_data::DECIMAL_RANGES)
    }
}

fn simple_lower(c: char) -> char {
    // Python's regex engine folds case with the simple (one char to one
    // char) mapping. Rust only exposes the full mapping, which differs for
    // exactly one lowercase: U+0130 gives "i" plus a combining dot.
    if c == '\u{130}' {
        return 'i';
    }
    let mut it = c.to_lowercase();
    match (it.next(), it.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

fn simple_upper(c: char) -> char {
    let mut it = c.to_uppercase();
    match (it.next(), it.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

#[inline]
fn in_letter_range(c: char) -> bool {
    c.is_ascii_uppercase() || ('\u{C0}'..='\u{DC}').contains(&c)
}

/// `[A-ZÀ-Ü]` under IGNORECASE. Python's sre lowercases the input and also
/// tests the uppercase of that, so `ı` and `ſ` match too.
#[inline]
pub(crate) fn is_letter(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    let l = simple_lower(c);
    in_letter_range(l) || in_letter_range(simple_upper(l))
}

/// `[_A-ZÀ-Ü]` under IGNORECASE.
#[inline]
fn is_letter_or_underscore(c: char) -> bool {
    c == '_' || is_letter(c)
}

/// Case-insensitive comparison of one input char with an ASCII uppercase
/// pattern letter.
#[inline]
fn ci_eq(c: char, upper: u8) -> bool {
    if c.is_ascii() {
        return c.to_ascii_uppercase() as u32 == upper as u32;
    }
    let l = simple_lower(c);
    l as u32 == upper.to_ascii_lowercase() as u32 || simple_upper(l) as u32 == upper as u32
}

// ---------------------------------------------------------------------------
// Cursor helpers
// ---------------------------------------------------------------------------

#[inline]
fn char_at(text: &str, i: usize) -> Option<char> {
    text.get(i..).and_then(|s| s.chars().next())
}

#[inline]
fn prev_char(text: &str, i: usize) -> Option<char> {
    text[..i].chars().next_back()
}

#[inline]
fn byte_at(text: &str, i: usize) -> Option<u8> {
    text.as_bytes().get(i).copied()
}

/// Match an ASCII keyword case-insensitively at `i`. Returns the end.
fn ci_word(text: &str, i: usize, word: &str) -> Option<usize> {
    let mut pos = i;
    for &b in word.as_bytes() {
        let c = char_at(text, pos)?;
        let ok = if b.is_ascii_alphabetic() { ci_eq(c, b.to_ascii_uppercase()) } else { c as u32 == b as u32 };
        if !ok {
            return None;
        }
        pos += c.len_utf8();
    }
    Some(pos)
}

/// `\s+` at `i`: at least one whitespace char. Returns the end.
fn ws1(text: &str, i: usize) -> Option<usize> {
    let end = ws0(text, i);
    (end > i).then_some(end)
}

/// `\s*` at `i`. Returns the end.
fn ws0(text: &str, i: usize) -> usize {
    let mut pos = i;
    for c in text[i..].chars() {
        if !is_space(c) {
            break;
        }
        pos += c.len_utf8();
    }
    pos
}

/// `\w*` at `i`. Returns the end.
fn words0(text: &str, i: usize) -> usize {
    let mut pos = i;
    for c in text[i..].chars() {
        if !is_word(c) {
            break;
        }
        pos += c.len_utf8();
    }
    pos
}

/// `\d*` at `i`. Returns the end and the number of digits.
fn digits0(text: &str, i: usize) -> (usize, usize) {
    let mut pos = i;
    let mut n = 0;
    for c in text[i..].chars() {
        if !is_digit(c) {
            break;
        }
        pos += c.len_utf8();
        n += 1;
    }
    (pos, n)
}

/// `\b` at `i`.
#[inline]
fn boundary(text: &str, i: usize) -> bool {
    let before = prev_char(text, i).is_some_and(is_word);
    let after = char_at(text, i).is_some_and(is_word);
    before != after
}

/// Byte offset of the char before `i` (for one-step backtracking).
#[inline]
fn step_back(text: &str, i: usize) -> usize {
    i - prev_char(text, i).map_or(0, char::len_utf8)
}

/// Try a list of alternatives in order; return the first that matches.
fn first_of(text: &str, i: usize, alts: &[&str]) -> Option<usize> {
    alts.iter().find_map(|w| ci_word(text, i, w))
}

// ---------------------------------------------------------------------------
// Built-in rules, one per entry of Python's SQL_REGEX
// ---------------------------------------------------------------------------

/// What a rule produces when it matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Emit a token of this type.
    Emit(TokenType),
    /// Look the matched text up in the keyword tables.
    Keyword,
}

/// Identifiers for the built-in rules, in Python's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    /// Line comment that starts with `+` (a SQL hint), through its line break: `--+ hint` or `# +hint`.
    CommentSingleHint,
    /// Line comment, through its line break: `-- text` or `# text` (the `#` must be followed by a space).
    CommentSingle,
    /// One line break: `\r\n`, `\r` or `\n`.
    Newline,
    /// One whitespace character (Python's lazy `\s+?`).
    Whitespace,
    /// `:=`.
    Assignment,
    /// `::`, as in the typecast `x::int`; emitted as punctuation.
    DoubleColon,
    /// `*`.
    Wildcard,
    /// Backtick-quoted name: `` `my col` ``; a doubled backtick inside does not end it.
    BacktickName,
    /// Name quoted with acute accents: `´my col´`; a doubled `´´` inside does not end it.
    AcuteName,
    /// A lone `?` placeholder.
    QuestionPlaceholder,
    /// Python-style placeholder: `%s` or `%(name)s`.
    PercentPlaceholder,
    /// `$`, `:` or `?` plus a word, not directly after a word character: `$1`, `:name`.
    PrefixedPlaceholder,
    /// Backslash plus a word: `\d`, `\copy`.
    Command,
    /// `CASE`, `IN`, `VALUES`, `USING`, `FROM` or `AS`, matched ahead of the name rules so `IN (` stays a keyword.
    SpecialKeyword,
    /// Name with an `@`, `#` or `##` prefix: `@var`, `#temp`, `##global`.
    AtName,
    /// Word that a `.` follows (not the `.` of a number like `.5`), lexed as a name: `t` in `t.col`.
    NameBeforeDot,
    /// Word directly after a `.`, lexed as a name: `col` in `t.col`.
    NameAfterDot,
    /// Word directly before `(`, lexed as a name even if it is a keyword: `count` in `count(*)`.
    NameBeforeParen,
    /// Hexadecimal number, optionally negative: `0xFF`, `-0x1a`.
    Hexadecimal,
    /// Number with an exponent: `1e10`, `-1.5E-3`.
    FloatExponent,
    /// Number with a decimal point: `1.5`, `1.`, `.5`; a letter or `_` must not follow (Python's `(?![_A-ZÀ-Ü])`).
    Float,
    /// Integer, optionally negative: `42`, `-7`; a letter or `_` must not follow (Python's `(?![_A-ZÀ-Ü])`).
    Integer,
    /// Single-quoted string: `'it''s'`; a `''` or `\'` inside does not end it.
    SingleString,
    /// Double-quoted name: `"my col"`; a `""` or `\"` inside does not end it.
    DoubleString,
    /// Python's fallback regex `(""|".*?[^\\]")`; it cannot match here and only keeps the rule order aligned.
    DoubleStringFallback,
    /// Bracket-quoted name: `[my col]`; not matched directly after a word character, `]` or `)`.
    BracketName,
    /// `JOIN` with its optional modifiers, as one keyword: `LEFT OUTER JOIN`.
    Join,
    /// `END`, alone or with `IF`, `LOOP`, `WHILE`, `FOR` or `CASE`, as one keyword: `END IF`.
    End,
    /// `IF EXISTS` or `IF NOT EXISTS`, as one keyword.
    IfExists,
    /// `NOT NULL`, as one keyword.
    NotNull,
    /// `ASC` or `DESC`, with `NULLS FIRST` or `NULLS LAST` if present, as one token: `DESC NULLS LAST`.
    OrderNulls,
    /// `ASC` or `DESC` alone (Python's separate `(ASC|DESC)\b` rule).
    Order,
    /// `NULLS FIRST` or `NULLS LAST`, as one token.
    Nulls,
    /// `UNION ALL`, as one keyword.
    UnionAll,
    /// `CREATE` or `CREATE OR REPLACE`, as one DDL keyword.
    Create,
    /// `DOUBLE PRECISION`, as one built-in type name.
    DoublePrecision,
    /// `GROUP BY`, as one keyword.
    GroupBy,
    /// `ORDER BY`, as one keyword.
    OrderBy,
    /// `PRIMARY KEY`, as one keyword.
    PrimaryKey,
    /// `HANDLER FOR`, as one keyword.
    HandlerFor,
    /// `GO` followed by a number, as one keyword: `GO 5`.
    Go,
    /// `LATERAL VIEW` plus `EXPLODE`, `INLINE`, `PARSE_URL_TUPLE`, `POSEXPLODE` or `STACK`, as one keyword.
    LateralView,
    /// Time zone cast with its quoted zone, as one token: `AT TIME ZONE 'UTC'`.
    TzCast,
    /// `LIKE`, `ILIKE` or `RLIKE`, with a leading `NOT` if present: `NOT LIKE`.
    Like,
    /// `REGEXP`, with a leading `NOT` and a trailing `BINARY` if present: `NOT REGEXP`.
    Regexp,
    /// Any word (`\w[$#\w]*`); the keyword tables decide between a keyword type and `Name`.
    Word,
    /// One of `;`, `:`, `(`, `)`, `[`, `]`, `,`, `.`.
    Punctuation,
    /// JSON operator such as `->`, `->>`, `#>`, `@>`, `<@`, `?|` or `#-`; also a single `-`.
    JsonOperator,
    /// A run of `<`, `>`, `=`, `~`, `!` characters: `=`, `<>`, `>=`, `!=`.
    Comparison,
    /// A run of `+`, `/`, `@`, `#`, `%`, `^`, `&`, `|`, `-` characters: `+`, `||`.
    Operator,
}

impl Builtin {
    /// The default rule list, same order as Python's `SQL_REGEX`.
    pub const DEFAULT: [Builtin; 50] = [
        Builtin::CommentSingleHint,
        Builtin::CommentSingle,
        Builtin::Newline,
        Builtin::Whitespace,
        Builtin::Assignment,
        Builtin::DoubleColon,
        Builtin::Wildcard,
        Builtin::BacktickName,
        Builtin::AcuteName,
        Builtin::QuestionPlaceholder,
        Builtin::PercentPlaceholder,
        Builtin::PrefixedPlaceholder,
        Builtin::Command,
        Builtin::SpecialKeyword,
        Builtin::AtName,
        Builtin::NameBeforeDot,
        Builtin::NameAfterDot,
        Builtin::NameBeforeParen,
        Builtin::Hexadecimal,
        Builtin::FloatExponent,
        Builtin::Float,
        Builtin::Integer,
        Builtin::SingleString,
        Builtin::DoubleString,
        Builtin::DoubleStringFallback,
        Builtin::BracketName,
        Builtin::Join,
        Builtin::End,
        Builtin::IfExists,
        Builtin::NotNull,
        Builtin::OrderNulls,
        Builtin::Order,
        Builtin::Nulls,
        Builtin::UnionAll,
        Builtin::Create,
        Builtin::DoublePrecision,
        Builtin::GroupBy,
        Builtin::OrderBy,
        Builtin::PrimaryKey,
        Builtin::HandlerFor,
        Builtin::Go,
        Builtin::LateralView,
        Builtin::TzCast,
        Builtin::Like,
        Builtin::Regexp,
        Builtin::Word,
        Builtin::Punctuation,
        Builtin::JsonOperator,
        Builtin::Comparison,
        Builtin::Operator,
    ];

    /// Token type (or keyword lookup) this rule produces.
    pub fn action(self) -> Action {
        use Action::Emit;
        use TokenType as T;
        match self {
            Builtin::CommentSingleHint => Emit(T::CommentSingleHint),
            Builtin::CommentSingle => Emit(T::CommentSingle),
            Builtin::Newline => Emit(T::Newline),
            Builtin::Whitespace => Emit(T::Whitespace),
            Builtin::Assignment => Emit(T::Assignment),
            Builtin::DoubleColon => Emit(T::Punctuation),
            Builtin::Wildcard => Emit(T::Wildcard),
            Builtin::BacktickName | Builtin::AcuteName => Emit(T::Name),
            Builtin::QuestionPlaceholder | Builtin::PercentPlaceholder | Builtin::PrefixedPlaceholder => {
                Emit(T::NamePlaceholder)
            }
            Builtin::Command => Emit(T::Command),
            Builtin::SpecialKeyword => Emit(T::Keyword),
            Builtin::AtName | Builtin::NameBeforeDot | Builtin::NameAfterDot | Builtin::NameBeforeParen => {
                Emit(T::Name)
            }
            Builtin::Hexadecimal => Emit(T::NumberHexadecimal),
            Builtin::FloatExponent | Builtin::Float => Emit(T::NumberFloat),
            Builtin::Integer => Emit(T::NumberInteger),
            Builtin::SingleString => Emit(T::StringSingle),
            Builtin::DoubleString | Builtin::DoubleStringFallback => Emit(T::StringSymbol),
            Builtin::BracketName => Emit(T::Name),
            Builtin::Join | Builtin::End | Builtin::IfExists | Builtin::NotNull => Emit(T::Keyword),
            Builtin::OrderNulls | Builtin::Order | Builtin::Nulls => Emit(T::KeywordOrder),
            Builtin::UnionAll => Emit(T::Keyword),
            Builtin::Create => Emit(T::KeywordDDL),
            Builtin::DoublePrecision => Emit(T::NameBuiltin),
            Builtin::GroupBy
            | Builtin::OrderBy
            | Builtin::PrimaryKey
            | Builtin::HandlerFor
            | Builtin::Go
            | Builtin::LateralView => Emit(T::Keyword),
            Builtin::TzCast => Emit(T::KeywordTZCast),
            Builtin::Like | Builtin::Regexp => Emit(T::OperatorComparison),
            Builtin::Word => Action::Keyword,
            Builtin::Punctuation => Emit(T::Punctuation),
            Builtin::JsonOperator => Emit(T::Operator),
            Builtin::Comparison => Emit(T::OperatorComparison),
            Builtin::Operator => Emit(T::Operator),
        }
    }

    /// Cheap pre-check on an ASCII first byte: false means the rule can't
    /// match here, so `try_match` is skipped. Each set is a superset of the
    /// rule's real first characters (both cases for keywords). Non-ASCII
    /// first chars always go to `try_match`, since case folding lets e.g.
    /// `ſ` match `S`.
    #[inline]
    fn may_start(self, b: u8) -> bool {
        let u = b.to_ascii_uppercase();
        match self {
            Builtin::CommentSingleHint | Builtin::CommentSingle => b == b'-' || b == b'#',
            Builtin::Newline => b == b'\r' || b == b'\n',
            Builtin::Whitespace => matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c | 0x1c..=0x1f),
            Builtin::Assignment | Builtin::DoubleColon => b == b':',
            Builtin::Wildcard => b == b'*',
            Builtin::BacktickName => b == b'`',
            Builtin::AcuteName | Builtin::DoubleStringFallback => false,
            Builtin::QuestionPlaceholder => b == b'?',
            Builtin::PercentPlaceholder => b == b'%',
            Builtin::PrefixedPlaceholder => matches!(b, b'$' | b':' | b'?'),
            Builtin::Command => b == b'\\',
            Builtin::SpecialKeyword => matches!(u, b'C' | b'I' | b'V' | b'U' | b'F' | b'A'),
            Builtin::AtName => b == b'@' || b == b'#',
            Builtin::NameBeforeDot | Builtin::NameAfterDot | Builtin::NameBeforeParen => b.is_ascii_alphabetic(),
            Builtin::Hexadecimal => b == b'-' || b == b'0',
            Builtin::FloatExponent | Builtin::Integer => b == b'-' || b.is_ascii_digit(),
            Builtin::Float => b == b'-' || b == b'.' || b.is_ascii_digit(),
            Builtin::SingleString => b == b'\'',
            Builtin::DoubleString => b == b'"',
            Builtin::BracketName => b == b'[',
            Builtin::Join => matches!(u, b'L' | b'R' | b'F' | b'I' | b'O' | b'S' | b'C' | b'N' | b'J'),
            Builtin::End => u == b'E',
            Builtin::IfExists => u == b'I',
            Builtin::NotNull | Builtin::Nulls => u == b'N',
            Builtin::OrderNulls | Builtin::Order => u == b'A' || u == b'D',
            Builtin::UnionAll => u == b'U',
            Builtin::Create => u == b'C',
            Builtin::DoublePrecision => u == b'D',
            Builtin::GroupBy | Builtin::Go => u == b'G',
            Builtin::OrderBy => u == b'O',
            Builtin::PrimaryKey => u == b'P',
            Builtin::HandlerFor => u == b'H',
            Builtin::LateralView => u == b'L',
            Builtin::TzCast => u == b'A' || u == b'W',
            Builtin::Like => matches!(u, b'N' | b'L' | b'I' | b'R'),
            Builtin::Regexp => u == b'N' || u == b'R',
            Builtin::Word => b.is_ascii_alphanumeric() || b == b'_',
            Builtin::Punctuation => matches!(b, b';' | b':' | b'(' | b')' | b'[' | b']' | b',' | b'.'),
            Builtin::JsonOperator => matches!(b, b'-' | b'#' | b'@' | b'<' | b'?'),
            Builtin::Comparison => matches!(b, b'<' | b'>' | b'=' | b'~' | b'!'),
            Builtin::Operator => matches!(b, b'+' | b'/' | b'@' | b'#' | b'%' | b'^' | b'&' | b'|' | b'-'),
        }
    }

    /// Try the rule at byte offset `i`. Returns the end offset on a match.
    /// `ctx` carries per-text facts some rules need (see [`Scan`]).
    fn try_match(self, text: &str, i: usize, ctx: &Scan) -> Option<usize> {
        let c = char_at(text, i)?;
        match self {
            // (--|# )\+.*?(\r\n|\r|\n|$)
            Builtin::CommentSingleHint => {
                let p = comment_prefix(text, i)?;
                if byte_at(text, p) != Some(b'+') {
                    return None;
                }
                Some(line_end(text, p + 1))
            }
            // (--|# ).*?(\r\n|\r|\n|$)
            Builtin::CommentSingle => {
                let p = comment_prefix(text, i)?;
                Some(line_end(text, p))
            }
            // (\r\n|\r|\n)
            Builtin::Newline => match c {
                '\r' if byte_at(text, i + 1) == Some(b'\n') => Some(i + 2),
                '\r' | '\n' => Some(i + 1),
                _ => None,
            },
            // \s+?  (lazy, so exactly one char)
            Builtin::Whitespace => is_space(c).then(|| i + c.len_utf8()),
            Builtin::Assignment => text[i..].starts_with(":=").then_some(i + 2),
            Builtin::DoubleColon => text[i..].starts_with("::").then_some(i + 2),
            Builtin::Wildcard => (c == '*').then_some(i + 1),
            // `(``|[^`])*`
            Builtin::BacktickName => quoted_doubling(text, i, '`'),
            // ´(´´|[^´])*´
            Builtin::AcuteName => quoted_doubling(text, i, '´'),
            Builtin::QuestionPlaceholder => (c == '?').then_some(i + 1),
            // %(\(\w+\))?s
            Builtin::PercentPlaceholder => {
                if c != '%' {
                    return None;
                }
                let p = i + 1;
                if byte_at(text, p) == Some(b'(') {
                    let w = words0(text, p + 1);
                    if w > p + 1 && byte_at(text, w) == Some(b')') {
                        if let Some(e) = char_at(text, w + 1).filter(|&c| ci_eq(c, b'S')) {
                            return Some(w + 1 + e.len_utf8());
                        }
                    }
                }
                char_at(text, p).filter(|&c| ci_eq(c, b'S')).map(|e| p + e.len_utf8())
            }
            // (?<!\w)[$:?]\w+
            Builtin::PrefixedPlaceholder => {
                if !matches!(c, '$' | ':' | '?') || prev_char(text, i).is_some_and(is_word) {
                    return None;
                }
                let w = words0(text, i + 1);
                (w > i + 1).then_some(w)
            }
            // \\\w+
            Builtin::Command => {
                if c != '\\' {
                    return None;
                }
                let w = words0(text, i + 1);
                (w > i + 1).then_some(w)
            }
            // (CASE|IN|VALUES|USING|FROM|AS)\b
            Builtin::SpecialKeyword => ["CASE", "IN", "VALUES", "USING", "FROM", "AS"]
                .iter()
                .filter_map(|w| ci_word(text, i, w))
                .find(|&e| boundary(text, e)),
            // (@|##|#)[A-ZÀ-Ü]\w+
            Builtin::AtName => ["@", "##", "#"].iter().find_map(|p| {
                let s = ci_word(text, i, p)?;
                let l = char_at(text, s).filter(|&c| is_letter(c))?;
                let a = s + l.len_utf8();
                let w = words0(text, a);
                (w > a).then_some(w)
            }),
            // [A-ZÀ-Ü]\w*(?=\s*\.(?!\d))
            Builtin::NameBeforeDot => {
                if !is_letter(c) {
                    return None;
                }
                let end = words0(text, i + c.len_utf8());
                let dot = ws0(text, end);
                if byte_at(text, dot) != Some(b'.') {
                    return None;
                }
                if char_at(text, dot + 1).is_some_and(is_digit) {
                    return None;
                }
                Some(end)
            }
            // (?<=\.)[A-ZÀ-Ü]\w*
            Builtin::NameAfterDot => {
                if !is_letter(c) || prev_char(text, i) != Some('.') {
                    return None;
                }
                Some(words0(text, i + c.len_utf8()))
            }
            // [A-ZÀ-Ü]\w*(?=\()
            Builtin::NameBeforeParen => {
                if !is_letter(c) {
                    return None;
                }
                let end = words0(text, i + c.len_utf8());
                (byte_at(text, end) == Some(b'(')).then_some(end)
            }
            // -?0x[\dA-F]+
            Builtin::Hexadecimal => {
                let p = if c == '-' { i + 1 } else { i };
                if byte_at(text, p) != Some(b'0') {
                    return None;
                }
                let x = char_at(text, p + 1).filter(|&c| ci_eq(c, b'X'))?;
                let start = p + 1 + x.len_utf8();
                let mut pos = start;
                for c in text[start..].chars() {
                    let hex = is_digit(c) || ['A', 'B', 'C', 'D', 'E', 'F'].iter().any(|&h| ci_eq(c, h as u8));
                    if !hex {
                        break;
                    }
                    pos += c.len_utf8();
                }
                (pos > start).then_some(pos)
            }
            // -?\d+(\.\d+)?E-?\d+
            Builtin::FloatExponent => {
                let p = if c == '-' { i + 1 } else { i };
                let (mut pos, n) = digits0(text, p);
                if n == 0 {
                    return None;
                }
                if byte_at(text, pos) == Some(b'.') {
                    let (f, m) = digits0(text, pos + 1);
                    if m > 0 && char_at(text, f).is_some_and(|c| ci_eq(c, b'E')) {
                        pos = f;
                    }
                }
                let e = char_at(text, pos).filter(|&c| ci_eq(c, b'E'))?;
                let mut q = pos + e.len_utf8();
                if byte_at(text, q) == Some(b'-') {
                    q += 1;
                }
                let (end, k) = digits0(text, q);
                (k > 0).then_some(end)
            }
            // (?![_A-ZÀ-Ü])-?(\d+(\.\d*)|\.\d+)(?![_A-ZÀ-Ü])
            Builtin::Float => {
                if is_letter_or_underscore(c) {
                    return None;
                }
                let p = if c == '-' { i + 1 } else { i };
                let ok_after = |e: usize| !char_at(text, e).is_some_and(is_letter_or_underscore);
                let (int_end, n) = digits0(text, p);
                if n > 0 {
                    // \d+\.\d*  -- \d+ can't give back (a '.' must follow).
                    if byte_at(text, int_end) != Some(b'.') {
                        return None;
                    }
                    let (frac_end, m) = digits0(text, int_end + 1);
                    if ok_after(frac_end) {
                        return Some(frac_end);
                    }
                    // Backtrack one digit: the next char is then a digit.
                    return (m > 0).then(|| step_back(text, frac_end));
                }
                // \.\d+
                if byte_at(text, p) != Some(b'.') {
                    return None;
                }
                let (frac_end, m) = digits0(text, p + 1);
                if m == 0 {
                    return None;
                }
                if ok_after(frac_end) {
                    return Some(frac_end);
                }
                (m > 1).then(|| step_back(text, frac_end))
            }
            // (?![_A-ZÀ-Ü])-?\d+(?![_A-ZÀ-Ü])
            Builtin::Integer => {
                if is_letter_or_underscore(c) {
                    return None;
                }
                let p = if c == '-' { i + 1 } else { i };
                let (end, n) = digits0(text, p);
                if n == 0 {
                    return None;
                }
                if !char_at(text, end).is_some_and(is_letter_or_underscore) {
                    return Some(end);
                }
                (n > 1).then(|| step_back(text, end))
            }
            // '(''|\\'|[^'])*'
            Builtin::SingleString => escaped_string(text, i, '\'', ctx.last_single),
            // "(""|\\"|[^"])*"
            Builtin::DoubleString => escaped_string(text, i, '"', ctx.last_double),
            // (""|".*?[^\\]") -- unreachable: it only runs when the rule
            // above failed, i.e. when no closing quote exists, and every
            // alternative here needs one. Kept so rule indices line up.
            Builtin::DoubleStringFallback => None,
            // (?<![\w\])])(\[[^\]\[]+\])
            Builtin::BracketName => {
                if c != '[' {
                    return None;
                }
                if prev_char(text, i).is_some_and(|p| is_word(p) || p == ']' || p == ')') {
                    return None;
                }
                let mut pos = i + 1;
                for c in text[i + 1..].chars() {
                    if c == '[' || c == ']' {
                        break;
                    }
                    pos += c.len_utf8();
                }
                (pos > i + 1 && byte_at(text, pos) == Some(b']')).then_some(pos + 1)
            }
            // ((LEFT\s+|RIGHT\s+|FULL\s+)?(INNER\s+|OUTER\s+|STRAIGHT\s+)?
            //  |(CROSS\s+|NATURAL\s+)?)?JOIN\b
            Builtin::Join => {
                let word_ws = |at: usize, alts: &[&str]| -> Option<usize> {
                    let e = first_of(text, at, alts)?;
                    ws1(text, e)
                };
                let join_at = |at: usize| -> Option<usize> {
                    let e = ci_word(text, at, "JOIN")?;
                    boundary(text, e).then_some(e)
                };
                // Python's backtracking order: (side, inner), (side),
                // (inner), (), then (cross|natural).
                let side = word_ws(i, &["LEFT", "RIGHT", "FULL"]);
                for first in [side, Some(i)].into_iter().flatten() {
                    if let Some(e) = word_ws(first, &["INNER", "OUTER", "STRAIGHT"]).and_then(join_at) {
                        return Some(e);
                    }
                    if let Some(e) = join_at(first) {
                        return Some(e);
                    }
                }
                word_ws(i, &["CROSS", "NATURAL"]).and_then(join_at)
            }
            // END(\s+IF|\s+LOOP|\s+WHILE|\s+FOR|\s+CASE)?\b
            Builtin::End => {
                let e = ci_word(text, i, "END")?;
                if let Some(s) = ws1(text, e) {
                    for w in ["IF", "LOOP", "WHILE", "FOR", "CASE"] {
                        if let Some(end) = ci_word(text, s, w) {
                            if boundary(text, end) {
                                return Some(end);
                            }
                        }
                    }
                }
                boundary(text, e).then_some(e)
            }
            // IF\s+(NOT\s+)?EXISTS\b
            Builtin::IfExists => {
                let e = ws1(text, ci_word(text, i, "IF")?)?;
                let not = ci_word(text, e, "NOT").and_then(|n| ws1(text, n));
                [not, Some(e)].into_iter().flatten().find_map(|s| {
                    let x = ci_word(text, s, "EXISTS")?;
                    boundary(text, x).then_some(x)
                })
            }
            // NOT\s+NULL\b
            Builtin::NotNull => seq_words(text, i, &["NOT", "NULL"]),
            // (ASC|DESC)(\s+NULLS\s+(FIRST|LAST))?\b
            Builtin::OrderNulls => {
                let e = first_of(text, i, &["ASC", "DESC"])?;
                let long = ws1(text, e)
                    .and_then(|s| ci_word(text, s, "NULLS"))
                    .and_then(|s| ws1(text, s))
                    .and_then(|s| first_of(text, s, &["FIRST", "LAST"]))
                    .filter(|&x| boundary(text, x));
                long.or_else(|| boundary(text, e).then_some(e))
            }
            // (ASC|DESC)\b
            Builtin::Order => {
                let e = first_of(text, i, &["ASC", "DESC"])?;
                boundary(text, e).then_some(e)
            }
            // NULLS\s+(FIRST|LAST)\b
            Builtin::Nulls => {
                let s = ws1(text, ci_word(text, i, "NULLS")?)?;
                let e = first_of(text, s, &["FIRST", "LAST"])?;
                boundary(text, e).then_some(e)
            }
            Builtin::UnionAll => seq_words(text, i, &["UNION", "ALL"]),
            // CREATE(\s+OR\s+REPLACE)?\b
            Builtin::Create => {
                let e = ci_word(text, i, "CREATE")?;
                let long = ws1(text, e)
                    .and_then(|s| ci_word(text, s, "OR"))
                    .and_then(|s| ws1(text, s))
                    .and_then(|s| ci_word(text, s, "REPLACE"))
                    .filter(|&x| boundary(text, x));
                long.or_else(|| boundary(text, e).then_some(e))
            }
            Builtin::DoublePrecision => seq_words(text, i, &["DOUBLE", "PRECISION"]),
            Builtin::GroupBy => seq_words(text, i, &["GROUP", "BY"]),
            Builtin::OrderBy => seq_words(text, i, &["ORDER", "BY"]),
            Builtin::PrimaryKey => seq_words(text, i, &["PRIMARY", "KEY"]),
            Builtin::HandlerFor => seq_words(text, i, &["HANDLER", "FOR"]),
            // GO(\s\d+)\b
            Builtin::Go => {
                let e = ci_word(text, i, "GO")?;
                let s = char_at(text, e).filter(|&c| is_space(c))?;
                let (end, n) = digits0(text, e + s.len_utf8());
                (n > 0 && boundary(text, end)).then_some(end)
            }
            // (LATERAL\s+VIEW\s+)(EXPLODE|INLINE|PARSE_URL_TUPLE|POSEXPLODE|STACK)\b
            Builtin::LateralView => {
                let s = ws1(text, ci_word(text, i, "LATERAL")?)?;
                let s = ws1(text, ci_word(text, s, "VIEW")?)?;
                let e = first_of(text, s, &["EXPLODE", "INLINE", "PARSE_URL_TUPLE", "POSEXPLODE", "STACK"])?;
                boundary(text, e).then_some(e)
            }
            // (AT|WITH')\s+TIME\s+ZONE\s+'[^']+'
            Builtin::TzCast => {
                let e = first_of(text, i, &["AT", "WITH'"])?;
                let s = ws1(text, e)?;
                let s = ws1(text, ci_word(text, s, "TIME")?)?;
                let s = ws1(text, ci_word(text, s, "ZONE")?)?;
                if byte_at(text, s) != Some(b'\'') {
                    return None;
                }
                let close = text[s + 1..].find('\'')? + s + 1;
                (close > s + 1).then_some(close + 1)
            }
            // (NOT\s+)?(LIKE|ILIKE|RLIKE)\b
            Builtin::Like => {
                let not = ci_word(text, i, "NOT").and_then(|n| ws1(text, n));
                [not, Some(i)].into_iter().flatten().find_map(|s| {
                    let e = first_of(text, s, &["LIKE", "ILIKE", "RLIKE"])?;
                    boundary(text, e).then_some(e)
                })
            }
            // (NOT\s+)?(REGEXP)(\s+(BINARY))?\b
            Builtin::Regexp => {
                let not = ci_word(text, i, "NOT").and_then(|n| ws1(text, n));
                [not, Some(i)].into_iter().flatten().find_map(|s| {
                    let e = ci_word(text, s, "REGEXP")?;
                    let long = ws1(text, e).and_then(|b| ci_word(text, b, "BINARY")).filter(|&x| boundary(text, x));
                    long.or_else(|| boundary(text, e).then_some(e))
                })
            }
            // \w[$#\w]*
            Builtin::Word => {
                if !is_word(c) {
                    return None;
                }
                let mut pos = i + c.len_utf8();
                for c in text[pos..].chars() {
                    if !(is_word(c) || c == '$' || c == '#') {
                        break;
                    }
                    pos += c.len_utf8();
                }
                Some(pos)
            }
            // [;:()\[\],\.]
            Builtin::Punctuation => matches!(c, ';' | ':' | '(' | ')' | '[' | ']' | ',' | '.').then_some(i + 1),
            // (\->>?|#>>?|@>|<@|\?\|?|\?&|\-|#\-)
            Builtin::JsonOperator => {
                let rest = &text.as_bytes()[i..];
                let two = |a: u8, b: u8| rest.len() >= 2 && rest[0] == a && rest[1] == b;
                if two(b'-', b'>') || two(b'#', b'>') {
                    Some(i + if rest.get(2) == Some(&b'>') { 3 } else { 2 })
                } else if two(b'@', b'>') || two(b'<', b'@') {
                    Some(i + 2)
                } else if c == '?' {
                    Some(i + if rest.get(1) == Some(&b'|') { 2 } else { 1 })
                } else if c == '-' {
                    Some(i + 1)
                } else if two(b'#', b'-') {
                    Some(i + 2)
                } else {
                    None
                }
            }
            // [<>=~!]+
            Builtin::Comparison => {
                let n =
                    text.as_bytes()[i..].iter().take_while(|b| matches!(b, b'<' | b'>' | b'=' | b'~' | b'!')).count();
                (n > 0).then_some(i + n)
            }
            // [+/@#%^&|^-]+
            Builtin::Operator => {
                let n = text.as_bytes()[i..]
                    .iter()
                    .take_while(|b| matches!(b, b'+' | b'/' | b'@' | b'#' | b'%' | b'^' | b'&' | b'|' | b'-'))
                    .count();
                (n > 0).then_some(i + n)
            }
        }
    }
}

/// `(--|# )` at `i`. Returns the end of the prefix.
fn comment_prefix(text: &str, i: usize) -> Option<usize> {
    let r = &text.as_bytes()[i..];
    (r.starts_with(b"--") || r.starts_with(b"# ")).then_some(i + 2)
}

/// `.*?(\r\n|\r|\n|$)` from `i`: up to and including the first line break.
fn line_end(text: &str, i: usize) -> usize {
    match text.as_bytes()[i..].iter().position(|&b| b == b'\r' || b == b'\n') {
        None => text.len(),
        Some(k) => {
            let p = i + k;
            if text.as_bytes()[p] == b'\r' && byte_at(text, p + 1) == Some(b'\n') {
                p + 2
            } else {
                p + 1
            }
        }
    }
}

/// `W1\s+W2\b` for a fixed sequence of words.
fn seq_words(text: &str, i: usize, words: &[&str]) -> Option<usize> {
    let mut pos = i;
    for (k, w) in words.iter().enumerate() {
        if k > 0 {
            pos = ws1(text, pos)?;
        }
        pos = ci_word(text, pos, w)?;
    }
    boundary(text, pos).then_some(pos)
}

/// `Q(QQ|[^Q])*Q` -- a quoted name where the quote is escaped by doubling.
/// The greedy loop gives back one `QQ` pair at a time until a closing quote
/// follows, so the result is the end after the last state that sits on a
/// quote.
fn quoted_doubling(text: &str, i: usize, q: char) -> Option<usize> {
    if char_at(text, i)? != q {
        return None;
    }
    let ql = q.len_utf8();
    let mut pos = i + ql;
    let mut last_pair_start = None;
    loop {
        match char_at(text, pos) {
            None => break,
            Some(c) if c == q => {
                if char_at(text, pos + ql) == Some(q) {
                    last_pair_start = Some(pos);
                    pos += 2 * ql;
                } else {
                    return Some(pos + ql);
                }
            }
            Some(c) => pos += c.len_utf8(),
        }
    }
    // Hit the end without a lone closing quote: backtrack to the last pair,
    // whose first quote then closes the literal.
    last_pair_start.map(|p| p + ql)
}

/// `Q(QQ|\\Q|[^Q])*Q`. The regex matches iff a quote occurs anywhere after
/// the opener; `last` is the offset of the last quote in the text, which
/// is enough to replay Python's backtracking without actually backtracking.
fn escaped_string(text: &str, i: usize, q: char, last: Option<usize>) -> Option<usize> {
    if char_at(text, i)? != q {
        return None;
    }
    let last = last?;
    if last <= i {
        return None;
    }
    let b = text.as_bytes();
    let qb = q as u8;
    let mut pos = i + 1;
    loop {
        let c = b[pos];
        if c == qb {
            if b.get(pos + 1) == Some(&qb) {
                // Doubled quote. Keep going only if a later quote can close.
                if last >= pos + 2 {
                    pos += 2;
                    continue;
                }
                return Some(pos + 1);
            }
            return Some(pos + 1);
        }
        if c == b'\\' && b.get(pos + 1) == Some(&qb) {
            if last >= pos + 2 {
                pos += 2;
                continue;
            }
            // Backtrack: the backslash is an ordinary char, and the quote
            // after it is the last one, so it closes the literal.
            return Some(pos + 2);
        }
        pos += char_at(text, pos).map_or(1, char::len_utf8);
    }
}

// ---------------------------------------------------------------------------
// Dollar-quoted literals and multiline comments
// ---------------------------------------------------------------------------

/// Opener / closer positions of `$tag$...$tag$` and `/* ... */`, collected
/// in one pass and paired on demand. Mirrors `find_delimited_spans()`.
#[derive(Default)]
struct DelimitedSpans {
    /// start -> (end of opener, tag index, token type).
    openers: HashMap<usize, (usize, usize, TokenType), BuildHasherDefault<Fnv1a>>,
    /// Per tag: closer starts and ends, ascending.
    closers: Vec<(Vec<usize>, Vec<usize>)>,
}

impl DelimitedSpans {
    fn find(text: &str) -> DelimitedSpans {
        let has_dollar = text.contains('$');
        let has_comment = text.contains("/*");
        let mut spans = DelimitedSpans::default();
        if !has_dollar && !has_comment {
            return spans;
        }
        let mut tags: HashMap<&str, usize> = HashMap::new();
        if has_dollar {
            for (start, _) in text.match_indices('$') {
                let Some(end) = dollar_tag_end(text, start) else {
                    continue;
                };
                let tag = &text[start..end];
                let next = tags.len();
                let t = *tags.entry(tag).or_insert(next);
                if t == spans.closers.len() {
                    spans.closers.push((Vec::new(), Vec::new()));
                }
                spans.closers[t].0.push(start);
                spans.closers[t].1.push(end);
                let blocked = prev_char(text, start).is_some_and(|p| is_word(p) || p == '"' || p == '$');
                if !blocked {
                    spans.openers.insert(start, (end, t, TokenType::Literal));
                }
            }
        }
        if has_comment {
            let t = spans.closers.len();
            spans.closers.push((Vec::new(), Vec::new()));
            for (start, _) in text.match_indices("/*") {
                let ttype = if byte_at(text, start + 2) == Some(b'+') {
                    (start + 3, TokenType::CommentMultilineHint)
                } else {
                    (start + 2, TokenType::CommentMultiline)
                };
                spans.openers.insert(start, (ttype.0, t, ttype.1));
            }
            for (start, _) in text.match_indices("*/") {
                spans.closers[t].0.push(start);
                spans.closers[t].1.push(start + 2);
            }
        }
        spans
    }

    #[inline]
    fn has_openers(&self) -> bool {
        !self.openers.is_empty()
    }

    fn resolve(&self, pos: usize) -> Option<Option<(usize, TokenType)>> {
        let &(opener_end, tag, ttype) = self.openers.get(&pos)?;
        let (starts, ends) = &self.closers[tag];
        let idx = starts.partition_point(|&s| s < opener_end);
        Some(starts.get(idx).map(|_| (ends[idx], ttype)))
    }
}

/// `\$(?:[_A-ZÀ-Ü]\w*)?\$` at `start` (which holds a `$`).
fn dollar_tag_end(text: &str, start: usize) -> Option<usize> {
    let p = start + 1;
    let c = char_at(text, p)?;
    if is_letter_or_underscore(c) {
        let w = words0(text, p + c.len_utf8());
        return (byte_at(text, w) == Some(b'$')).then_some(w + 1);
    }
    (c == '$').then_some(p + 1)
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

/// FNV-1a: much faster than SipHash for the short keys of the keyword
/// table. The keys are fixed SQL words, so hash flooding is not a concern.
#[derive(Default)]
pub(crate) struct Fnv1a(u64);

impl Hasher for Fnv1a {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf2_9ce4_8422_2325 } else { self.0 };
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        self.0 = h;
    }
}

/// A user-supplied rule: an anchored regex plus the token type it emits.
#[derive(Clone, Debug)]
pub struct CustomRule {
    regex: regex_automata::meta::Regex,
    action: Action,
}

/// One entry in the lexer's rule list.
#[derive(Clone, Debug)]
pub enum Rule {
    /// One of the built-in rules.
    Builtin(Builtin),
    /// A user-supplied regex rule.
    Custom(CustomRule),
}

/// Per-text facts computed once before scanning.
struct Scan {
    last_single: Option<usize>,
    last_double: Option<usize>,
}

/// A configurable SQL lexer.
///
/// [`Lexer::default()`] gives the same rules and keyword tables as Python
/// sqlparse's default instance. Unlike Python there is no mutable global
/// singleton: build a `Lexer`, change it, and pass it to the `*_with`
/// entry points. Because it is the one configuration object every entry
/// point takes, it also carries the grouping [`Limits`].
#[derive(Clone, Debug)]
pub struct Lexer {
    rules: Vec<Rule>,
    keywords: HashMap<String, TokenType, BuildHasherDefault<Fnv1a>>,
    limits: Limits,
}

static DEFAULT_LEXER: LazyLock<Lexer> = LazyLock::new(Lexer::new);

impl Default for Lexer {
    fn default() -> Self {
        Lexer::new()
    }
}

impl Lexer {
    /// The default lexer (built-in rules plus all keyword tables).
    pub fn new() -> Lexer {
        let mut lx = Lexer::empty();
        lx.rules = Builtin::DEFAULT.iter().map(|&b| Rule::Builtin(b)).collect();
        for table in keywords_data::DEFAULT_ORDER {
            lx.add_keywords(table.iter().copied());
        }
        lx
    }

    /// A shared, lazily built default instance.
    pub fn default_instance() -> &'static Lexer {
        &DEFAULT_LEXER
    }

    /// A lexer with no rules and no keywords (Python's `clear()`).
    pub fn empty() -> Lexer {
        Lexer { rules: Vec::new(), keywords: HashMap::default(), limits: Limits::default() }
    }

    /// Grouping limits used by `parse_with` / `format_with`.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Change the grouping limits (Python: assigning
    /// `sqlparse.engine.grouping.MAX_GROUPING_DEPTH` / `MAX_GROUPING_TOKENS`).
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }

    /// Replace the rule list.
    pub fn set_rules(&mut self, rules: Vec<Rule>) {
        self.rules = rules;
    }

    /// The current rule list.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// Insert a regex rule at `index` (same indexing as Python's
    /// `SQL_REGEX`). The pattern is matched case-insensitively and anchored
    /// at the current position, like Python's `pattern.match(text, pos)`:
    /// `\b` and `^` see the text before that position. The syntax is the
    /// `regex` crate's, so lookbehind and backreferences are not supported.
    ///
    /// # Errors
    ///
    /// [`SqlParseError::InvalidPattern`] if the pattern does not compile.
    pub fn insert_regex(&mut self, index: usize, pattern: &str, ttype: TokenType) -> Result<(), SqlParseError> {
        let rule = Lexer::regex_rule(pattern, Action::Emit(ttype))?;
        self.rules.insert(index.min(self.rules.len()), rule);
        Ok(())
    }

    /// Build a custom rule. See [`Lexer::insert_regex`] for how it matches.
    ///
    /// # Errors
    ///
    /// [`SqlParseError::InvalidPattern`] if the pattern does not compile.
    pub fn regex_rule(pattern: &str, action: Action) -> Result<Rule, SqlParseError> {
        let regex = regex_automata::meta::Regex::builder()
            .syntax(regex_automata::util::syntax::Config::new().case_insensitive(true))
            .build(pattern)
            .map_err(|e| SqlParseError::InvalidPattern(e.to_string()))?;
        Ok(Rule::Custom(CustomRule { regex, action }))
    }

    /// Add a keyword table. Earlier tables win on conflicts, as in Python
    /// where dictionaries are searched in the order they were added.
    pub fn add_keywords<'a, I>(&mut self, table: I)
    where
        I: IntoIterator<Item = (&'a str, TokenType)>,
    {
        for (k, v) in table {
            self.keywords.entry(k.to_string()).or_insert(v);
        }
    }

    /// Forget all keyword tables.
    pub fn clear_keywords(&mut self) {
        self.keywords.clear();
    }

    /// Classify a word: its keyword type, or `Name`.
    pub fn keyword_type(&self, value: &str) -> TokenType {
        let mut buf = [0u8; 64];
        if value.len() <= buf.len() && value.is_ascii() {
            let up = &mut buf[..value.len()];
            up.copy_from_slice(value.as_bytes());
            up.make_ascii_uppercase();
            // SAFETY-free: ASCII stays valid UTF-8.
            let key = std::str::from_utf8(up).unwrap_or(value);
            return self.keywords.get(key).copied().unwrap_or(TokenType::Name);
        }
        self.keywords.get(&value.to_uppercase()).copied().unwrap_or(TokenType::Name)
    }

    /// Tokenize `text` into `(type, value)` pairs.
    pub fn tokenize<'t>(&self, text: &'t str) -> Vec<(TokenType, &'t str)> {
        let mut out = Vec::with_capacity(text.len() / 8 + 1);
        self.tokenize_into(text, |tt, s| out.push((tt, s)));
        out
    }

    /// Tokenize `text`, calling `emit` for each token.
    pub fn tokenize_into<'t>(&self, text: &'t str, mut emit: impl FnMut(TokenType, &'t str)) {
        self.tokenize_while(text, |ttype, value| {
            emit(ttype, value);
            true
        });
    }

    /// Tokenize `text`, calling `emit` for each token until it returns
    /// `false`.
    pub(crate) fn tokenize_while<'t>(&self, text: &'t str, mut emit: impl FnMut(TokenType, &'t str) -> bool) {
        let spans = DelimitedSpans::find(text);
        let scan = Scan { last_single: text.rfind('\''), last_double: text.rfind('"') };
        let mut pos = 0;
        'outer: while pos < text.len() {
            if spans.has_openers() {
                if let Some(Some((end, ttype))) = spans.resolve(pos) {
                    if !emit(ttype, &text[pos..end]) {
                        return;
                    }
                    pos = end;
                    continue;
                }
            }
            let first = text.as_bytes()[pos];
            let ascii = first < 0x80;
            for rule in &self.rules {
                let (end, action) = match rule {
                    Rule::Builtin(b) if ascii && !b.may_start(first) => continue,
                    Rule::Builtin(b) => match b.try_match(text, pos, &scan) {
                        Some(e) => (e, b.action()),
                        None => continue,
                    },
                    Rule::Custom(c) => {
                        // Search the whole text anchored at `pos`, so that
                        // look-around such as `\b` sees what comes before.
                        let input = regex_automata::Input::new(text)
                            .span(pos..text.len())
                            .anchored(regex_automata::Anchored::Yes);
                        match c.regex.search(&input) {
                            Some(m) => (m.end(), c.action),
                            None => continue,
                        }
                    }
                };
                if end == pos {
                    // Only a custom regex can match empty. Python would
                    // crash on that (islice with a negative count); skip it.
                    continue;
                }
                let value = &text[pos..end];
                let tt = match action {
                    Action::Emit(tt) => tt,
                    Action::Keyword => self.keyword_type(value),
                };
                if !emit(tt, value) {
                    return;
                }
                pos = end;
                continue 'outer;
            }
            let ch = char_at(text, pos).map_or(1, char::len_utf8);
            if !emit(TokenType::Error, &text[pos..pos + ch]) {
                return;
            }
            pos += ch;
        }
    }
}

/// Tokenize with the default lexer.
#[must_use]
pub fn tokenize(text: &str) -> Vec<(TokenType, &str)> {
    Lexer::default_instance().tokenize(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenType as T;

    fn lex(s: &str) -> Vec<(TokenType, &str)> {
        tokenize(s)
    }

    #[test]
    fn letter_class_matches_python_on_every_code_point() {
        // `[A-Z\u{c0}-\u{dc}]` under re.IGNORECASE matches 62 non-ASCII code
        // points in Python 3.12: U+00C0..U+00DC, U+00E0..U+00FC without
        // U+00F7, and five that fold into the ranges.
        let got: Vec<u32> = (0x80..=0x10_FFFFu32).filter(|&c| char::from_u32(c).is_some_and(is_letter)).collect();
        let mut want: Vec<u32> = (0xC0..=0xDC).chain(0xE0..=0xFC).filter(|&c| c != 0xF7).collect();
        want.extend([0x130, 0x131, 0x17F, 0x212A, 0x212B]);
        assert_eq!(got, want);
    }

    #[test]
    fn literal_letters_fold_like_python() {
        // The non-ASCII code points that match an ASCII letter under
        // re.IGNORECASE: two for I, one each for K and S, none for the rest.
        for upper in b'A'..=b'Z' {
            let got: Vec<u32> =
                (0x80..=0x10_FFFFu32).filter(|&c| char::from_u32(c).is_some_and(|ch| ci_eq(ch, upper))).collect();
            let want: &[u32] = match upper {
                b'I' => &[0x130, 0x131],
                b'K' => &[0x212A],
                b'S' => &[0x17F],
                _ => &[],
            };
            assert_eq!(got, want, "letter {}", upper as char);
        }
    }

    #[test]
    fn dotted_capital_i_is_a_letter() {
        // Python 0.6.1 on the same inputs.
        assert_eq!(lex("1\u{130}x"), vec![(T::Name, "1\u{130}x")]);
        assert_eq!(lex("@\u{130}sim"), vec![(T::Name, "@\u{130}sim")]);
        assert_eq!(lex("a \u{130}N (1)")[2], (T::Keyword, "\u{130}N"));
    }

    #[test]
    fn integer_backtracks_before_letters() {
        assert_eq!(lex("123abc"), vec![(T::NumberInteger, "12"), (T::Name, "3abc")]);
    }

    #[test]
    fn float_backtracks_before_letters() {
        assert_eq!(lex("1.5a")[0], (T::NumberFloat, "1."));
    }

    #[test]
    fn single_string_backtracks_on_trailing_pair() {
        assert_eq!(lex("'a''")[0], (T::StringSingle, "'a'"));
        assert_eq!(lex(r"'a\'")[0], (T::StringSingle, r"'a\'"));
        assert_eq!(lex(r"'a\' b'")[0], (T::StringSingle, r"'a\' b'"));
    }

    #[test]
    fn backtick_backtracks() {
        assert_eq!(lex("`a``")[0], (T::Name, "`a`"));
        assert_eq!(lex("`a``b`")[0], (T::Name, "`a``b`"));
    }

    #[test]
    fn dollar_and_comment_spans() {
        assert_eq!(lex("$$a$$")[0], (T::Literal, "$$a$$"));
        assert_eq!(lex("/* x */")[0], (T::CommentMultiline, "/* x */"));
        assert_eq!(lex("/*+ x */")[0], (T::CommentMultilineHint, "/*+ x */"));
    }

    #[test]
    fn keywords_and_joins() {
        assert_eq!(lex("left outer join")[0], (T::Keyword, "left outer join"));
        assert_eq!(lex("select")[0], (T::KeywordDML, "select"));
        assert_eq!(lex("end if")[0], (T::Keyword, "end if"));
        assert_eq!(lex("end ifx")[0], (T::Keyword, "end"));
    }
}
