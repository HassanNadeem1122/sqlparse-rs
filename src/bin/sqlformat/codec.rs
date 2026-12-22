//! Text codecs for `--encoding`, resolved and applied the way Python's
//! `open(..., encoding=...)` does.

use std::collections::HashMap;

use crate::codec_data::{NAMES, TABLES, UNDEFINED};

/// A text codec, resolved from a Python codec name.
///
/// Names are resolved with Python's own list of codecs and aliases
/// (`codec_data.rs`, written by `tools/gen_codecs.py`), after Python's
/// normalization of the name. What a name resolves to decides the variant:
///
/// * UTF-8, UTF-8 with signature, latin-1, ASCII, UTF-16 and UTF-32 are
///   implemented here and match Python.
/// * Single-byte codecs that extend ASCII (cp1252, cp437, iso8859-2,
///   koi8-r, mac-roman, ...) use the table Python itself decodes with,
///   also from `codec_data.rs`, so undefined bytes and unencodable
///   characters are errors exactly where they are in Python.
/// * The multi-byte Chinese, Japanese and Korean codecs listed in
///   [`whatwg`] go to `encoding_rs`. Its tables are those of the WHATWG
///   Encoding Standard, which differ from Python's in some places.
/// * Every other codec Python has (EBCDIC code pages, UTF-7, cp932, ...)
///   is rejected as unsupported.
pub(crate) enum Codec {
    Utf8 {
        /// `utf-8-sig`: skip a leading BOM when reading, write one.
        sig: bool,
    },
    Latin1,
    Ascii,
    /// `None`: `utf-16`, where the BOM gives the byte order.
    Utf16(Option<Endian>),
    /// `None`: `utf-32`, where the BOM gives the byte order.
    Utf32(Option<Endian>),
    /// The chars of bytes 0x80..=0xFF; lower bytes are ASCII.
    Table(&'static [u16; 128]),
    Whatwg(&'static encoding_rs::Encoding),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Endian {
    Little,
    Big,
}

/// Python's normalization of a codec name (`_Py_normalize_encoding`): ASCII
/// letters and digits in lower case and `.` are kept, every run of other
/// characters between them becomes one `_`.
fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut punct = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '.' {
            if punct && !out.is_empty() {
                out.push('_');
            }
            punct = false;
            out.push(c.to_ascii_lowercase());
        } else {
            punct = true;
        }
    }
    out
}

/// The name of the Python codec that `name` resolves to
/// (`encodings.search_function`), or `None` for a name Python rejects.
fn python_codec(name: &str) -> Option<&'static str> {
    let find = |n: &str| NAMES.binary_search_by(|entry| entry.0.cmp(n)).ok().map(|i| NAMES[i]);
    let norm = normalize(name);
    if let Some((_, _, codec)) = find(&norm) {
        return Some(codec);
    }
    // A name with a dot is tried once more as an alias, with `_` for `.`.
    if norm.contains('.') {
        if let Some((_, true, codec)) = find(&norm.replace('.', "_")) {
            return Some(codec);
        }
    }
    None
}

/// The codecs handed to `encoding_rs`, by Python codec name. WHATWG has
/// one table for GBK and GB2312.
fn whatwg(codec: &str) -> Option<&'static encoding_rs::Encoding> {
    Some(match codec {
        "gbk" | "gb2312" => encoding_rs::GBK,
        "gb18030" => encoding_rs::GB18030,
        "big5" => encoding_rs::BIG5,
        "shift_jis" => encoding_rs::SHIFT_JIS,
        "euc_jp" => encoding_rs::EUC_JP,
        "euc_kr" => encoding_rs::EUC_KR,
        "iso2022_jp" => encoding_rs::ISO_2022_JP,
        _ => return None,
    })
}

impl Codec {
    /// Resolve a codec name as Python does. The error is the message to
    /// report: `unknown encoding` for a name Python does not know,
    /// `unsupported encoding` for a codec Python has and this tool lacks.
    pub(crate) fn lookup(name: &str) -> Result<Codec, String> {
        let codec = python_codec(name).ok_or_else(|| format!("unknown encoding: {name}"))?;
        Ok(match codec {
            "utf-8" => Codec::Utf8 { sig: false },
            "utf-8-sig" => Codec::Utf8 { sig: true },
            "iso8859-1" => Codec::Latin1,
            "ascii" => Codec::Ascii,
            "utf-16" => Codec::Utf16(None),
            "utf-16-le" => Codec::Utf16(Some(Endian::Little)),
            "utf-16-be" => Codec::Utf16(Some(Endian::Big)),
            "utf-32" => Codec::Utf32(None),
            "utf-32-le" => Codec::Utf32(Some(Endian::Little)),
            "utf-32-be" => Codec::Utf32(Some(Endian::Big)),
            _ => {
                if let Ok(i) = TABLES.binary_search_by(|entry| entry.0.cmp(codec)) {
                    Codec::Table(&TABLES[i].1)
                } else if let Some(encoding) = whatwg(codec) {
                    Codec::Whatwg(encoding)
                } else {
                    return Err(format!("unsupported encoding: {name}"));
                }
            }
        })
    }

    /// Decode bytes like Python's text-mode `open(..., encoding=name)`:
    /// strict decoding, then universal newlines (CRLF and CR become LF).
    /// `name` is the encoding as the user wrote it, for the message.
    pub(crate) fn decode(&self, bytes: &[u8], name: &str) -> Result<String, String> {
        let bad = || format!("'{name}' codec can't decode the input");
        let bad_byte = |i: usize| format!("'{name}' codec can't decode byte 0x{:02x} in position {i}", bytes[i]);
        let text: String = match self {
            Codec::Utf8 { sig } => {
                let b = if *sig { bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes) } else { bytes };
                std::str::from_utf8(b).map_err(|_| bad())?.to_string()
            }
            Codec::Latin1 => bytes.iter().map(|&b| char::from(b)).collect(),
            Codec::Ascii => match bytes.iter().position(|b| !b.is_ascii()) {
                Some(i) => return Err(bad_byte(i)),
                None => bytes.iter().map(|&b| char::from(b)).collect(),
            },
            Codec::Table(table) => {
                let mut text = String::with_capacity(bytes.len());
                for (i, &b) in bytes.iter().enumerate() {
                    let unit = if b < 0x80 { u16::from(b) } else { table[usize::from(b - 0x80)] };
                    match char::from_u32(u32::from(unit)) {
                        Some(c) if unit != UNDEFINED => text.push(c),
                        _ => return Err(bad_byte(i)),
                    }
                }
                text
            }
            // The BOM is required: Python's text files use the incremental
            // decoder, which raises without one (`bytes.decode` does not).
            Codec::Utf16(None) => match bytes {
                [] => String::new(),
                [0xFF, 0xFE, rest @ ..] => decode_utf16(rest, Endian::Little).ok_or_else(bad)?,
                [0xFE, 0xFF, rest @ ..] => decode_utf16(rest, Endian::Big).ok_or_else(bad)?,
                [_] => return Err(bad()),
                _ => return Err("UTF-16 stream does not start with BOM".into()),
            },
            Codec::Utf16(Some(endian)) => decode_utf16(bytes, *endian).ok_or_else(bad)?,
            Codec::Utf32(None) => match bytes {
                [] => String::new(),
                [0xFF, 0xFE, 0, 0, rest @ ..] => decode_utf32(rest, Endian::Little).ok_or_else(bad)?,
                [0, 0, 0xFE, 0xFF, rest @ ..] => decode_utf32(rest, Endian::Big).ok_or_else(bad)?,
                [_] | [_, _] | [_, _, _] => return Err(bad()),
                _ => return Err("UTF-32 stream does not start with BOM".into()),
            },
            Codec::Utf32(Some(endian)) => decode_utf32(bytes, *endian).ok_or_else(bad)?,
            Codec::Whatwg(encoding) => {
                let (text, had_errors) = encoding.decode_without_bom_handling(bytes);
                if had_errors {
                    return Err(bad());
                }
                text.into_owned()
            }
        };
        Ok(if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text })
    }

    /// Encode for writing a file. Fails, like Python, when a char has no
    /// mapping. `utf-16` and `utf-32` write a BOM and little-endian units,
    /// which is what Python writes on a little-endian machine.
    pub(crate) fn encode(&self, text: &str, name: &str) -> Result<Vec<u8>, String> {
        let bad = || format!("'{name}' codec can't encode the output");
        match self {
            Codec::Utf8 { sig } => {
                let mut out = if *sig { b"\xEF\xBB\xBF".to_vec() } else { Vec::new() };
                out.extend_from_slice(text.as_bytes());
                Ok(out)
            }
            Codec::Latin1 => text.chars().map(|c| u8::try_from(u32::from(c)).map_err(|_| bad())).collect(),
            Codec::Ascii => {
                if text.is_ascii() {
                    Ok(text.as_bytes().to_vec())
                } else {
                    Err(bad())
                }
            }
            Codec::Table(table) => {
                // The reverse of the decoding table. Where a char has two
                // bytes the higher one wins, as in Python: mac-arabic
                // writes a space as 0xA0.
                let mut reverse: HashMap<u32, u8> = (0u8..0x80).map(|b| (u32::from(b), b)).collect();
                for (b, &unit) in (0x80u8..=0xFF).zip(table.iter()) {
                    if unit != UNDEFINED {
                        reverse.insert(u32::from(unit), b);
                    }
                }
                text.chars().map(|c| reverse.get(&u32::from(c)).copied().ok_or_else(bad)).collect()
            }
            Codec::Utf16(endian) => {
                let mut out = Vec::with_capacity(2 * text.len() + 2);
                if endian.is_none() {
                    out.extend_from_slice(&[0xFF, 0xFE]);
                }
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&match endian {
                        Some(Endian::Big) => unit.to_be_bytes(),
                        _ => unit.to_le_bytes(),
                    });
                }
                Ok(out)
            }
            Codec::Utf32(endian) => {
                let mut out = Vec::with_capacity(4 * text.len() + 4);
                if endian.is_none() {
                    out.extend_from_slice(&[0xFF, 0xFE, 0, 0]);
                }
                for c in text.chars() {
                    out.extend_from_slice(&match endian {
                        Some(Endian::Big) => u32::from(c).to_be_bytes(),
                        _ => u32::from(c).to_le_bytes(),
                    });
                }
                Ok(out)
            }
            Codec::Whatwg(encoding) => {
                let (bytes, used, had_errors) = encoding.encode(text);
                if had_errors || used != *encoding {
                    return Err(bad());
                }
                Ok(bytes.into_owned())
            }
        }
    }
}

/// Strict UTF-16 without BOM handling: `None` for an odd number of bytes
/// or an unpaired surrogate.
fn decode_utf16(bytes: &[u8], endian: Endian) -> Option<String> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units = bytes.chunks_exact(2).map(|pair| match endian {
        Endian::Little => u16::from_le_bytes([pair[0], pair[1]]),
        Endian::Big => u16::from_be_bytes([pair[0], pair[1]]),
    });
    char::decode_utf16(units).collect::<Result<String, _>>().ok()
}

/// Strict UTF-32 without BOM handling: `None` for a length that is not a
/// multiple of four, a surrogate, or a value above U+10FFFF.
fn decode_utf32(bytes: &[u8], endian: Endian) -> Option<String> {
    if bytes.len() % 4 != 0 {
        return None;
    }
    bytes
        .chunks_exact(4)
        .map(|quad| {
            let quad = [quad[0], quad[1], quad[2], quad[3]];
            char::from_u32(match endian {
                Endian::Little => u32::from_le_bytes(quad),
                Endian::Big => u32::from_be_bytes(quad),
            })
        })
        .collect()
}
