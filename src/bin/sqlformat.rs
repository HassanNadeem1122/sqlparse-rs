//! `sqlformat`: command-line front end, a port of `sqlparse/cli.py`.
//!
//! Options, messages and exit codes follow the Python tool (which uses
//! argparse): usage errors exit with 2, formatting errors with 1.

use std::io::{Read, Write};
use std::process::ExitCode;

use sqlparse::{Case, FormatOptions, OutputLanguage};

const USAGE: &str = "usage: sqlformat [OPTIONS] FILE [FILE ...]";

const HELP: &str = "\
usage: sqlformat [OPTIONS] FILE [FILE ...]

Format FILE according to OPTIONS. Use \"-\" as FILE to read from stdin.

positional arguments:
  filename              file(s) to format (use \"-\" for stdin)

options:
  -h, --help            show this help message and exit
  -o, --outfile FILE    write output to FILE (defaults to stdout)
  --in-place            format files in-place (overwrite existing files)
  --version             show program's version number and exit

Formatting Options:
  -k, --keywords CHOICE
                        change case of keywords, CHOICE is one of \"upper\",
                        \"lower\", \"capitalize\"
  -i, --identifiers CHOICE
                        change case of identifiers, CHOICE is one of \"upper\",
                        \"lower\", \"capitalize\"
  -l, --language LANG   output a snippet in programming language LANG, choices
                        are \"python\", \"php\"
  --strip-comments      remove comments
  -r, --reindent        reindent statements
  --indent_width INDENT_WIDTH
                        indentation width (defaults to 2 spaces)
  --indent_after_first  indent after first line of statement (e.g. SELECT)
  --indent_columns      indent all columns by indent_width instead of keyword
                        length
  -a, --reindent_aligned
                        reindent statements to aligned format
  -s, --use_space_around_operators
                        place spaces around mathematical operators
  --wrap_after WRAP_AFTER
                        Column after which lists should be wrapped
  --comma_first COMMA_FIRST
                        Insert linebreak before comma (default False)
  --compact COMPACT     Try to produce more compact output (default False)
  --encoding ENCODING   Specify the input encoding (default utf-8)
";

/// Parsed command line (mirrors the argparse namespace).
#[derive(Default)]
struct Args {
    filenames: Vec<String>,
    outfile: Option<String>,
    inplace: bool,
    keyword_case: Option<Case>,
    identifier_case: Option<Case>,
    output_format: Option<OutputLanguage>,
    strip_comments: bool,
    reindent: bool,
    indent_width: i64,
    indent_after_first: bool,
    indent_columns: bool,
    reindent_aligned: bool,
    use_space_around_operators: bool,
    wrap_after: i64,
    comma_first: bool,
    compact: bool,
    encoding: String,
}

enum ParseOutcome {
    Run(Args),
    Exit(ExitCode),
}

/// Long options: (name, takes value).
const LONG: &[(&str, bool)] = &[
    ("--help", false),
    ("--outfile", true),
    ("--in-place", false),
    ("--version", false),
    ("--keywords", true),
    ("--identifiers", true),
    ("--language", true),
    ("--strip-comments", false),
    ("--reindent", false),
    ("--indent_width", true),
    ("--indent_after_first", false),
    ("--indent_columns", false),
    ("--reindent_aligned", false),
    ("--use_space_around_operators", false),
    ("--wrap_after", true),
    ("--comma_first", true),
    ("--compact", true),
    ("--encoding", true),
];

fn short_to_long(c: char) -> Option<&'static str> {
    Some(match c {
        'h' => "--help",
        'o' => "--outfile",
        'k' => "--keywords",
        'i' => "--identifiers",
        'l' => "--language",
        'r' => "--reindent",
        'a' => "--reindent_aligned",
        's' => "--use_space_around_operators",
        _ => return None,
    })
}

fn usage_error(msg: &str) -> ParseOutcome {
    eprintln!("{USAGE}\nsqlformat: error: {msg}");
    ParseOutcome::Exit(ExitCode::from(2))
}

/// Resolve a long option, allowing unambiguous prefixes like argparse.
fn resolve_long(name: &str) -> Result<(&'static str, bool), String> {
    if let Some(&(n, v)) = LONG.iter().find(|(n, _)| *n == name) {
        return Ok((n, v));
    }
    let hits: Vec<_> = LONG.iter().filter(|(n, _)| n.starts_with(name)).collect();
    match hits.as_slice() {
        [(n, v)] => Ok((n, *v)),
        [] => Err(format!("unrecognized arguments: {name}")),
        many => {
            let names: Vec<&str> = many.iter().map(|(n, _)| *n).collect();
            Err(format!("ambiguous option: {name} could match {}", names.join(", ")))
        }
    }
}

fn parse_case(opt: &str, v: &str) -> Result<Case, String> {
    Case::parse(v)
        .ok_or_else(|| format!("argument {opt}: invalid choice: '{v}' (choose from 'upper', 'lower', 'capitalize')"))
}

fn parse_int(opt: &str, v: &str) -> Result<i64, String> {
    v.trim().parse::<i64>().map_err(|_| format!("argument {opt}: invalid int value: '{v}'"))
}

/// argparse `type=bool`: any non-empty string is true.
fn parse_pybool(v: &str) -> bool {
    !v.is_empty()
}

fn apply(args: &mut Args, name: &str, value: Option<String>) -> Result<Option<ParseOutcome>, String> {
    let v = value.unwrap_or_default();
    match name {
        "--help" => {
            print!("{HELP}");
            return Ok(Some(ParseOutcome::Exit(ExitCode::SUCCESS)));
        }
        "--version" => {
            println!("{}", sqlparse::VERSION);
            return Ok(Some(ParseOutcome::Exit(ExitCode::SUCCESS)));
        }
        "--outfile" => args.outfile = Some(v),
        "--in-place" => args.inplace = true,
        "--keywords" => args.keyword_case = Some(parse_case("-k/--keywords", &v)?),
        "--identifiers" => args.identifier_case = Some(parse_case("-i/--identifiers", &v)?),
        "--language" => {
            args.output_format = Some(match v.as_str() {
                "python" => OutputLanguage::Python,
                "php" => OutputLanguage::Php,
                _ => {
                    return Err(format!("argument -l/--language: invalid choice: '{v}' (choose from 'python', 'php')"))
                }
            })
        }
        "--strip-comments" => args.strip_comments = true,
        "--reindent" => args.reindent = true,
        "--indent_width" => args.indent_width = parse_int("--indent_width", &v)?,
        "--indent_after_first" => args.indent_after_first = true,
        "--indent_columns" => args.indent_columns = true,
        "--reindent_aligned" => args.reindent_aligned = true,
        "--use_space_around_operators" => args.use_space_around_operators = true,
        "--wrap_after" => args.wrap_after = parse_int("--wrap_after", &v)?,
        "--comma_first" => args.comma_first = parse_pybool(&v),
        "--compact" => args.compact = parse_pybool(&v),
        "--encoding" => args.encoding = v,
        _ => unreachable!("unknown option {name}"),
    }
    Ok(None)
}

fn parse_args(argv: Vec<String>) -> ParseOutcome {
    let mut args = Args { indent_width: 2, encoding: "utf-8".into(), ..Default::default() };
    let mut it = argv.into_iter().peekable();
    let mut only_positional = false;
    while let Some(arg) = it.next() {
        if only_positional || arg == "-" || !arg.starts_with('-') {
            args.filenames.push(arg);
            continue;
        }
        if arg == "--" {
            only_positional = true;
            continue;
        }
        let step: Result<Option<ParseOutcome>, String> = (|| {
            if arg.starts_with("--") {
                let (name, inline) = match arg.split_once('=') {
                    Some((n, v)) => (n.to_string(), Some(v.to_string())),
                    None => (arg.clone(), None),
                };
                let (long, takes) = resolve_long(&name)?;
                let value = if takes {
                    match inline {
                        Some(v) => Some(v),
                        None => Some(it.next().ok_or_else(|| format!("argument {long}: expected one argument"))?),
                    }
                } else {
                    if let Some(v) = inline {
                        return Err(format!("argument {long}: ignored explicit argument '{v}'"));
                    }
                    None
                };
                return apply(&mut args, long, value);
            }
            // Short options, possibly clustered (-rs) or with an attached
            // value (-kupper).
            let chars: Vec<char> = arg[1..].chars().collect();
            let mut i = 0;
            while i < chars.len() {
                let c = chars[i];
                let long = short_to_long(c).ok_or_else(|| format!("unrecognized arguments: {arg}"))?;
                let takes = LONG.iter().any(|(n, v)| *n == long && *v);
                if takes {
                    let rest: String = chars[i + 1..].iter().collect();
                    let value = if !rest.is_empty() {
                        rest
                    } else {
                        it.next().ok_or_else(|| format!("argument -{c}/{long}: expected one argument"))?
                    };
                    return apply(&mut args, long, Some(value));
                }
                if let Some(out) = apply(&mut args, long, None)? {
                    return Ok(Some(out));
                }
                i += 1;
            }
            Ok(None)
        })();
        match step {
            Err(msg) => return usage_error(&msg),
            Ok(Some(out)) => return out,
            Ok(None) => {}
        }
    }
    if args.filenames.is_empty() {
        return usage_error("the following arguments are required: filename");
    }
    ParseOutcome::Run(args)
}

fn error(msg: &str) -> u8 {
    eprintln!("[ERROR] {msg}");
    1
}

/// A text codec, resolved from a Python codec name.
///
/// `encoding_rs` follows the WHATWG Encoding Standard, which maps
/// `latin-1`, `iso-8859-1` and `ascii` to windows-1252. Python does not:
/// its latin-1 maps every byte to the code point of the same value, and
/// its ascii rejects bytes above 0x7F. Those two, plus UTF-8, are handled
/// here; everything else goes to `encoding_rs`.
enum Codec {
    Utf8 { strip_bom: bool },
    Latin1,
    Ascii,
    Cp1252,
    Other(&'static encoding_rs::Encoding),
}

/// Python's codec-name normalization: case-insensitive, and `-`, `_` and
/// spaces are interchangeable.
fn codec_for(name: &str) -> Option<Codec> {
    let n: String =
        name.trim().to_ascii_lowercase().chars().map(|c| if c == '_' || c == ' ' { '-' } else { c }).collect();
    Some(match n.as_str() {
        "utf-8" | "utf8" | "u8" | "utf" | "cp65001" => Codec::Utf8 { strip_bom: false },
        "utf-8-sig" | "utf8-sig" => Codec::Utf8 { strip_bom: true },
        "latin-1" | "latin1" | "latin" | "l1" | "iso-8859-1" | "iso8859-1" | "8859" | "cp819" | "iso-ir-100" => {
            Codec::Latin1
        }
        "ascii" | "us-ascii" | "646" | "us" => Codec::Ascii,
        "cp1252" | "windows-1252" => Codec::Cp1252,
        "cp936" | "ms936" => Codec::Other(encoding_rs::GBK),
        other => Codec::Other(encoding_rs::Encoding::for_label(other.as_bytes())?),
    })
}

/// Python cp1252 leaves these five bytes undefined (WHATWG maps them to
/// C1 controls).
const CP1252_UNDEFINED: [u8; 5] = [0x81, 0x8D, 0x8F, 0x90, 0x9D];

/// Decode bytes like Python's text-mode `open(..., encoding=enc)`:
/// strict decoding plus universal newlines (CRLF and CR become LF).
fn decode(bytes: &[u8], enc: &str) -> Result<String, String> {
    let codec = codec_for(enc).ok_or_else(|| format!("unknown encoding: {enc}"))?;
    let bad = || format!("'{enc}' codec can't decode the input");
    let text: String = match codec {
        Codec::Utf8 { strip_bom } => {
            let b = if strip_bom { bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes) } else { bytes };
            std::str::from_utf8(b).map_err(|_| bad())?.to_string()
        }
        Codec::Latin1 => bytes.iter().map(|&b| b as char).collect(),
        Codec::Ascii => {
            if !bytes.is_ascii() {
                return Err(bad());
            }
            bytes.iter().map(|&b| b as char).collect()
        }
        Codec::Cp1252 => {
            if bytes.iter().any(|b| CP1252_UNDEFINED.contains(b)) {
                return Err(bad());
            }
            encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned()
        }
        Codec::Other(e) => {
            let (text, had_errors) = e.decode_without_bom_handling(bytes);
            if had_errors {
                return Err(bad());
            }
            text.into_owned()
        }
    };
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// Encode for writing. Fails, like Python, when a char has no mapping.
fn encode(text: &str, enc: &str) -> Result<Vec<u8>, String> {
    let codec = codec_for(enc).ok_or_else(|| format!("unknown encoding: {enc}"))?;
    let bad = || format!("'{enc}' codec can't encode the output");
    match codec {
        Codec::Utf8 { strip_bom } => {
            let mut out = if strip_bom { b"\xEF\xBB\xBF".to_vec() } else { Vec::new() };
            out.extend_from_slice(text.as_bytes());
            Ok(out)
        }
        Codec::Latin1 => text.chars().map(|c| u8::try_from(c as u32).map_err(|_| bad())).collect(),
        Codec::Ascii => {
            if text.is_ascii() {
                Ok(text.as_bytes().to_vec())
            } else {
                Err(bad())
            }
        }
        Codec::Cp1252 | Codec::Other(_) => {
            let e = match codec {
                Codec::Other(e) => e,
                _ => encoding_rs::WINDOWS_1252,
            };
            let (bytes, used, had_errors) = e.encode(text);
            // encoding_rs can only encode to UTF-8 for UTF-16 labels; treat
            // a silent switch of output encoding as an error too.
            if had_errors || used != e {
                return Err(bad());
            }
            Ok(bytes.into_owned())
        }
    }
}

fn format_opts(args: &Args) -> Result<FormatOptions, String> {
    if args.indent_width < 1 {
        return Err("indent_width requires a positive integer".into());
    }
    if args.wrap_after < 0 {
        return Err("wrap_after requires a positive integer".into());
    }
    Ok(FormatOptions {
        keyword_case: args.keyword_case,
        identifier_case: args.identifier_case,
        output_format: args.output_format,
        strip_comments: args.strip_comments,
        reindent: args.reindent,
        indent_width: Some(args.indent_width as usize),
        indent_after_first: args.indent_after_first,
        indent_columns: args.indent_columns,
        reindent_aligned: args.reindent_aligned,
        use_space_around_operators: args.use_space_around_operators,
        wrap_after: args.wrap_after as usize,
        comma_first: args.comma_first,
        compact: args.compact,
        ..Default::default()
    })
}

fn process_file(filename: &str, args: &Args) -> u8 {
    if filename == "-" && args.inplace {
        return error("Cannot use --in-place with stdin");
    }
    let bytes = if filename == "-" {
        let mut buf = Vec::new();
        if let Err(e) = std::io::stdin().read_to_end(&mut buf) {
            return error(&format!("Failed to read {filename}: {e}"));
        }
        buf
    } else {
        match std::fs::read(filename) {
            Ok(b) => b,
            Err(e) => return error(&format!("Failed to read {filename}: {e}")),
        }
    };
    let data = match decode(&bytes, &args.encoding) {
        Ok(d) => d,
        Err(e) => return error(&format!("Failed to read {filename}: {e}")),
    };

    // Format before touching the destination, so an error can't leave an
    // empty or truncated file behind.
    let opts = match format_opts(args).and_then(|o| {
        sqlparse::formatter::validate_options(&o).map_err(|e| e.to_string())?;
        Ok(o)
    }) {
        Ok(o) => o,
        Err(e) => return error(&format!("Invalid options: {e}")),
    };
    let s = match sqlparse::format(&data, &opts) {
        Ok(s) => s,
        Err(e) => return error(&format!("Failed to format {filename}: {e}")),
    };

    let outfile = if args.inplace {
        filename.to_string()
    } else if let Some(o) = &args.outfile {
        o.clone()
    } else {
        let mut out = std::io::stdout().lock();
        return match out.write_all(s.as_bytes()).and_then(|_| out.flush()) {
            Ok(()) => 0,
            // A closed pipe (`sqlformat x.sql | head`) is not an error.
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => 0,
            Err(e) => error(&format!("Failed to write output: {e}")),
        };
    };
    // Encode before opening, so an encoding failure leaves the file intact.
    let bytes = match encode(&s, &args.encoding) {
        Ok(b) => b,
        Err(e) => return error(&format!("Failed to write {outfile}: {e}")),
    };
    match std::fs::write(&outfile, bytes) {
        Ok(()) => 0,
        Err(e) => error(&format!("Failed to open {outfile}: {e}")),
    }
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1).collect()) {
        ParseOutcome::Run(a) => a,
        ParseOutcome::Exit(code) => return code,
    };
    if args.filenames.len() > 1 {
        if args.outfile.is_some() {
            return ExitCode::from(error("Cannot use -o/--outfile with multiple files"));
        }
        if !args.inplace {
            return ExitCode::from(error("Multiple files require --in-place flag"));
        }
    }
    let mut code = 0;
    for f in &args.filenames {
        let r = process_file(f, &args);
        if r != 0 {
            code = r;
        }
    }
    ExitCode::from(code)
}
