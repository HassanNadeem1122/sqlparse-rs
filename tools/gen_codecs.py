"""Generate the codec data of the `sqlformat` binary from Python itself.

Writes two files:

* src/bin/sqlformat/codec_data.rs: every codec name Python resolves, the
  table of each single-byte codec, and the zero digits `int()` accepts.
* tests/files/codecs_expected.json: what Python decodes and encodes with
  those codecs, for tests/cli.rs.

Asking Python, rather than using the WHATWG tables of `encoding_rs`, keeps
`--encoding` identical to `open(..., encoding=...)` in Python: cp1252 has
five undefined bytes there, latin-1 is not windows-1252, and so on.

A codec gets a table when its `encodings` module is a charmap codec whose
bytes 0x00-0x7F decode to themselves. The script then checks, and stops if
it is not so, that decoding is one byte to one char with no state, and that
encoding is the reverse of the table with the highest byte winning where a
char appears twice.

Run from the crate root with Python 3.12:  python tools/gen_codecs.py
"""
import codecs
import encodings
import encodings.aliases
import importlib
import json
import pkgutil
import sys
import unicodedata

RS_OUT = 'src/bin/sqlformat/codec_data.rs'
JSON_OUT = 'tests/files/codecs_expected.json'
UNDEFINED = 0xFFFF

# Windows-only codecs: listed by hand so that the output does not depend on
# the platform the script runs on.
PLATFORM_NAMES = {'ansi': 'mbcs', 'dbcs': 'mbcs', 'mbcs': 'mbcs', 'oem': 'oem'}

# Spellings checked by tests/cli.rs; Python's answer is recorded for each.
SPELLINGS = [
    'UTF-8', 'utf8', 'UTF_8', 'utf 8', 'utf--8', '-utf-8-', ' utf-8 ', 'utf.8', 'U8', 'utf', 'cp65001',
    'utf-8-sig', 'UTF_8_SIG', 'utf8-sig', 'utf-16', 'UTF16', 'u16', 'utf-16-le', 'utf_16_le', 'UTF 16 LE',
    'utf-16le', 'UTF-16BE', 'unicodebigunmarked', 'utf-32', 'U32', 'utf_32_le', 'UTF-32BE',
    'latin-1', 'Latin1', 'latin', 'L1', 'iso-8859-1', 'ISO_8859-1:1987', 'iso8859', '8859', 'cp819',
    'iso_8859.1', 'ascii', 'US-ASCII', '646', 'ANSI_X3.4-1968', 'ansi_x3.4_1968',
    'cp437', 'CP437', 'IBM437', '437', 'cp850', '1252', 'cp1252', 'windows-1252', 'Windows_1252', 'cp-1252',
    'win1252', 'latin5', 'iso-8859-9', 'ISO8859_15', 'latin9', 'koi8-r', 'KOI8_U', 'macintosh', 'mac-roman',
    'macroman', 'x-mac-roman', 'cp866', 'ruscii', 'tis-620', 'thai',
    'gbk', 'GBK', 'cp936', '936', 'gb2312', 'euc-cn', 'gb18030', 'big5', 'big5-tw', 'shift_jis', 'Shift-JIS',
    'sjis', 'euc-jp', 'ujis', 'euc_kr', 'korean', 'ks_c_5601-1987', 'iso-2022-jp', 'csISO2022JP',
    'cp932', 'ms932', 'windows-31j', 'cp949', 'uhc', 'cp950', 'big5hkscs', 'johab', 'hz', 'utf-7',
    'cp037', 'cp500', 'cp864', 'idna', 'punycode', 'unicode_escape', 'raw-unicode-escape', 'rot13', 'hex',
    'base64', 'zlib', 'undefined', 'charmap', 'aliases', 'unicode', 'utf-9', 'no-such-codec', '', '-', '.',
    'utf\u00e98', 'utf\u20138',
]


def normalize(name):
    """What `codecs.lookup` does to a name before the search (C code)."""
    out, punct = [], False
    for ch in name:
        if ch.isascii() and (ch.isalnum() or ch == '.'):
            if punct and out:
                out.append('_')
            punct = False
            out.append(ch.lower())
        else:
            punct = True
    return ''.join(out)


def lookup(name):
    try:
        return codecs.lookup(name)
    except LookupError:
        return None


def decode_table(codec):
    table = []
    for b in range(256):
        try:
            text = bytes([b]).decode(codec)
        except UnicodeDecodeError:
            text = None
        table.append(text)
    return table


ALL_CHARS = ''.join(chr(c) for c in range(0x110000) if not 0xD800 <= c <= 0xDFFF)


def check_single_byte(codec, table):
    """Stop unless `codec` is exactly the table: stateless both ways."""
    for b, text in enumerate(table):
        assert text is None or len(text) == 1, (codec, b)
        assert b >= 0x80 or text == chr(b), (codec, b)
        assert text is None or ord(text) < UNDEFINED, (codec, b)
    for b1 in range(256):
        for b2 in range(256):
            want = None if table[b1] is None or table[b2] is None else table[b1] + table[b2]
            try:
                got = bytes([b1, b2]).decode(codec)
            except UnicodeDecodeError:
                got = None
            assert got == want, (codec, b1, b2)
    # Encoding: the reverse of the table, the highest byte winning.
    reverse = {text: b for b, text in enumerate(table) if text is not None}
    want = bytes(reverse[ch] for ch in ALL_CHARS if ch in reverse)
    assert ALL_CHARS.encode(codec, 'ignore') == want, codec


def main():
    if sys.version_info[:2] != (3, 12):
        print(f'warning: the port targets Python 3.12, this is {sys.version.split()[0]}', file=sys.stderr)

    aliases = encodings.aliases.aliases
    modules = sorted(m.name for m in pkgutil.iter_modules(encodings.__path__))

    # Every name Python resolves, in the form `normalize` returns. A name is
    # looked up as an alias first, then as a module of the `encodings`
    # package. Names with a dot are only tried as aliases, with the dots
    # replaced by underscores.
    names = {}
    for name in sorted(set(aliases) | set(modules)):
        if name in PLATFORM_NAMES:
            continue
        info = lookup(name)
        if info is not None:
            assert normalize(name) == name, name
            names[name] = (info.name, name in aliases)
    for name, codec in PLATFORM_NAMES.items():
        names[name] = (codec, name != codec)

    # Single-byte tables.
    tables = {}
    for module in modules:
        info = lookup(module)
        if info is None or not info._is_text_encoding or info.name in tables:
            continue
        if not hasattr(importlib.import_module('encodings.' + module), 'decoding_table'):
            continue
        table = decode_table(module)
        if any(table[b] != chr(b) for b in range(0x80)):
            continue  # EBCDIC and other codecs that are not ASCII supersets
        if info.name == 'iso8859-1':
            continue  # latin-1: every byte is its own code point, no table needed
        check_single_byte(module, table)
        tables[info.name] = table

    zeros = [c for c in range(0x110000) if unicodedata.category(chr(c)) == 'Nd' and unicodedata.digit(chr(c)) == 0]
    digits = [c for c in range(0x110000) if unicodedata.category(chr(c)) == 'Nd']
    assert digits == [z + i for z in zeros for i in range(10)]
    for c in digits:
        assert int(chr(c)) == unicodedata.digit(chr(c))

    version = '.'.join(map(str, sys.version_info[:2]))
    out = [
        f'// @generated by tools/gen_codecs.py from Python {version} '
        f'(Unicode {unicodedata.unidata_version}). Do not edit.',
        '//! Codec names and single-byte codec tables, as Python defines them.',
        '',
        '/// Table entry of a byte the codec does not define (Python raises).',
        f'pub(crate) const UNDEFINED: u16 = 0x{UNDEFINED:04X};',
        '',
        '/// Every codec name Python resolves, normalized and sorted: the name,',
        '/// whether it is an alias (the only names tried with `.` read as `_`),',
        "/// and the codec's own name.",
        '#[rustfmt::skip]',
        'pub(crate) static NAMES: &[(&str, bool, &str)] = &[',
    ]
    out += [f'    ("{name}", {str(alias).lower()}, "{codec}"),' for name, (codec, alias) in sorted(names.items())]
    out += [
        '];',
        '',
        '/// Single-byte codecs, sorted by name: the chars of bytes 0x80..=0xFF.',
        '/// Bytes 0x00..=0x7F are ASCII in all of them.',
        '#[rustfmt::skip]',
        'pub(crate) static TABLES: &[(&str, [u16; 128])] = &[',
    ]
    for codec, table in sorted(tables.items()):
        out.append(f'    ("{codec}", [')
        cells = [UNDEFINED if t is None else ord(t) for t in table[0x80:]]
        for i in range(0, 128, 16):
            out.append('        ' + ' '.join(f'0x{c:04X},' for c in cells[i:i + 16]))
        out.append('    ]),')
    out += [
        '];',
        '',
        '/// The digit zero of every run of ten decimal digits (category Nd):',
        '/// `int()` reads all of them.',
        '#[rustfmt::skip]',
        'pub(crate) static DECIMAL_ZEROS: &[u32] = &[',
    ]
    for i in range(0, len(zeros), 10):
        out.append('    ' + ' '.join(f'0x{z:X},' for z in zeros[i:i + 10]))
    out += ['];', '']
    with open(RS_OUT, 'w', newline='\n', encoding='utf-8') as fh:
        fh.write('\n'.join(out))

    # Fixture for tests/cli.rs.
    single = {}
    for codec, table in sorted(tables.items()):
        defined = ''.join(t for t in table[0x80:] if t is not None)
        single[codec] = {
            # chars of bytes 0x80..0xFF, null where Python raises
            'decode': table[0x80:],
            # the bytes Python writes for "select '<those chars>'"
            'encoded': f"select '{defined}'".encode(codec).hex(),
        }
    spellings = {}
    for name in SPELLINGS:
        info = lookup(name)
        spellings[name] = PLATFORM_NAMES.get(normalize(name), info.name if info else None)
    fixture = {
        'python': version,
        'names': {name: codec for name, (codec, _) in sorted(names.items())},
        'single_byte': single,
        'spellings': spellings,
    }
    with open(JSON_OUT, 'w', newline='\n', encoding='utf-8') as fh:
        json.dump(fixture, fh, ensure_ascii=True, indent=1)
        fh.write('\n')

    codecs_known = sorted({codec for codec, _ in names.values()})
    print(f'{len(names)} names, {len(codecs_known)} codecs, {len(tables)} single-byte tables, {len(zeros)} zeros')
    print('single-byte:', ' '.join(sorted(tables)))
    print('others:', ' '.join(c for c in codecs_known if c not in tables))


main()
