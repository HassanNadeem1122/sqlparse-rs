//! Helpers that reproduce Python `str` methods exactly.
//!
//! Rust's `trim`, `lines` and `split_whitespace` use slightly different
//! character sets than Python's `strip`, `splitlines` and `split`. Output
//! of the formatter depends on these, so they are spelled out here.

use crate::lexer::is_space;

/// Python `str.isspace()` for one char.
#[inline]
pub fn py_isspace(c: char) -> bool {
    is_space(c)
}

/// Python `str.strip()`.
pub fn py_strip(s: &str) -> &str {
    s.trim_matches(py_isspace)
}

/// Python `str.rstrip()`.
pub fn py_rstrip(s: &str) -> &str {
    s.trim_end_matches(py_isspace)
}

/// Python `str.split()` with no arguments.
pub fn py_split_ws(s: &str) -> impl Iterator<Item = &str> {
    s.split(py_isspace).filter(|p| !p.is_empty())
}

#[inline]
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// True if `str.splitlines()` would find a line break anywhere in `s`.
pub(crate) fn has_line_break(s: &str) -> bool {
    if s.is_ascii() {
        s.bytes().any(|b| is_line_break(b as char))
    } else {
        s.chars().any(is_line_break)
    }
}

/// Python `str.splitlines()` (without `keepends`).
pub fn py_splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if is_line_break(c) {
            out.push(&s[start..i]);
            let mut next = i + c.len_utf8();
            if c == '\r' {
                if let Some(&(j, '\n')) = it.peek() {
                    it.next();
                    next = j + 1;
                }
            }
            start = next;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Python `len(s)`: number of code points.
#[inline]
pub fn py_len(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.chars().count()
    }
}

/// Python `s[:n]` by code points.
pub fn py_prefix(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Python `str.capitalize()`: first char upper (title) case, rest lower.
pub fn py_capitalize(s: &str) -> String {
    let mut cs = s.chars();
    match cs.next() {
        None => String::new(),
        Some(f) => {
            let mut out: String = title_case(f);
            out.extend(cs.flat_map(char::to_lowercase));
            out
        }
    }
}

fn title_case(c: char) -> String {
    // Titlecase differs from uppercase only for a handful of digraphs.
    match c {
        'Ǆ' | 'ǅ' | 'ǆ' => "ǅ".into(),
        'Ǉ' | 'ǈ' | 'ǉ' => "ǈ".into(),
        'Ǌ' | 'ǋ' | 'ǌ' => "ǋ".into(),
        'Ǳ' | 'ǲ' | 'ǳ' => "ǲ".into(),
        _ => c.to_uppercase().collect(),
    }
}

/// Python `str.lower()`.
pub fn py_lower(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else {
        s.to_lowercase()
    }
}

/// Python `str.upper()`.
pub fn py_upper(s: &str) -> String {
    crate::sql::py_upper(s)
}

/// `utils.split_unquoted_newlines`: split on CR, LF and CRLF, except
/// inside quoted strings. A backslash escapes the next char (not a
/// newline); a quote that is never closed is plain text.
pub fn split_unquoted_newlines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let length = b.len();
    let mut lines = Vec::new();
    let mut line_start = 0;
    let mut pos = 0;
    // Remember where an unclosed string's scan ended so later quotes of
    // the same kind before that point are not rescanned (GHSA-3r5h-5jcg-gmgg).
    let mut unclosed_dq = 0usize;
    let mut unclosed_sq = 0usize;
    while pos < length {
        let c = b[pos];
        if c == b'\r' || c == b'\n' {
            lines.push(&text[line_start..pos]);
            pos += if b[pos..].starts_with(b"\r\n") { 2 } else { 1 };
            line_start = pos;
        } else if c == b'"' || c == b'\'' {
            let limit = if c == b'"' { &mut unclosed_dq } else { &mut unclosed_sq };
            if pos >= *limit {
                let end = string_content_end(b, pos + 1, c);
                if end < length && b[end] == c {
                    pos = end + 1;
                    continue;
                }
                *limit = end;
            }
            pos += 1;
        } else {
            while pos < length && !matches!(b[pos], b'\r' | b'\n' | b'\'' | b'"') {
                pos += 1;
            }
        }
    }
    lines.push(&text[line_start..]);
    lines
}

/// `(?:[^Q\\]|\\.)*` from `pos`. `.` does not match a newline, so a
/// backslash before a newline ends the content.
fn string_content_end(b: &[u8], mut pos: usize, q: u8) -> usize {
    while pos < b.len() {
        let c = b[pos];
        if c == q {
            break;
        }
        if c == b'\\' {
            match b.get(pos + 1) {
                Some(&b'\n') | None => break,
                Some(_) => {
                    // Skip the escaped char (may be multi-byte).
                    pos += 1;
                    pos += utf8_len(b[pos]);
                    continue;
                }
            }
        }
        pos += 1;
    }
    pos
}

#[inline]
fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_matches_python() {
        assert_eq!(py_splitlines("a\nb\r\nc\rd"), vec!["a", "b", "c", "d"]);
        assert_eq!(py_splitlines("a\n"), vec!["a"]);
        assert_eq!(py_splitlines(""), Vec::<&str>::new());
        assert_eq!(py_splitlines("a\x0bb"), vec!["a", "b"]);
        assert_eq!(py_splitlines("\n"), vec![""]);
    }

    #[test]
    fn has_line_break_agrees_with_splitlines() {
        for c in (0..=0x2100u32).filter_map(char::from_u32) {
            for s in [format!("{c}"), format!("a{c}"), format!("a{c}b"), format!("é{c}")] {
                let lines = py_splitlines(&s);
                let one_whole_line = lines.len() == 1 && lines[0].len() == s.len();
                assert_eq!(has_line_break(&s), !one_whole_line, "{s:?}");
            }
        }
    }

    #[test]
    fn split_unquoted() {
        let cases: &[(&str, &[&str])] = &[
            ("", &[""]),
            ("select 1", &["select 1"]),
            ("a\nb\r\nc\rd", &["a", "b", "c", "d"]),
            ("a\n", &["a", ""]),
            ("select 'a\nb'\nfrom t", &["select 'a\nb'", "from t"]),
            ("select \"a\r\nb\"\nfrom t", &["select \"a\r\nb\"", "from t"]),
            ("'a\\'\nb'\nc", &["'a\\'\nb'", "c"]),
            ("\"a\\\"\nb\"\nc", &["\"a\\\"\nb\"", "c"]),
            ("'a\"\nb'\nc", &["'a\"\nb'", "c"]),
            ("a'b\nc", &["a'b", "c"]),
            ("a\"b\nc", &["a\"b", "c"]),
            ("'a\\\nb'\nc", &["'a\\", "b'", "c"]),
        ];
        for (text, expected) in cases {
            assert_eq!(&split_unquoted_newlines(text), expected, "{text:?}");
        }
    }

    #[test]
    fn capitalize() {
        assert_eq!(py_capitalize("sELECT"), "Select");
        assert_eq!(py_capitalize(""), "");
    }
}
