//! Command-line parsing: a port of the parts of Python's `argparse` that
//! `sqlparse/cli.py` uses.
//!
//! The steps and their order follow `ArgumentParser._parse_known_args` of
//! Python 3.12, so that the same command line is accepted, or rejected with
//! the same message, as by the Python tool:
//!
//! 1. Each argument is classified as an option (`O`) or a plain argument
//!    (`A`) by [`parse_optional`]. Everything after `--` is plain.
//! 2. Options and positionals are consumed alternately. An option that
//!    takes a value only takes a plain argument. The positional `filename`
//!    takes one run of plain arguments; what is left over is "unrecognized".
//! 3. A missing `filename` is reported before unrecognized arguments.

use std::ffi::OsString;

use sqlparse_rs::{Case, OutputLanguage};

use crate::codec_data::DECIMAL_ZEROS;

pub(crate) const USAGE: &str = "usage: sqlformat [OPTIONS] FILE [FILE ...]";

/// `COLUMNS=80 sqlformat --help` of the Python tool, Python 3.12.
pub(crate) const HELP: &str = "\
usage: sqlformat [OPTIONS] FILE [FILE ...]

Format FILE according to OPTIONS. Use \"-\" as FILE to read from stdin.

positional arguments:
  filename              file(s) to format (use \"-\" for stdin)

options:
  -h, --help            show this help message and exit
  -o FILE, --outfile FILE
                        write output to FILE (defaults to stdout)
  --in-place            format files in-place (overwrite existing files)
  --version             show program's version number and exit

Formatting Options:
  -k CHOICE, --keywords CHOICE
                        change case of keywords, CHOICE is one of \"upper\",
                        \"lower\", \"capitalize\"
  -i CHOICE, --identifiers CHOICE
                        change case of identifiers, CHOICE is one of \"upper\",
                        \"lower\", \"capitalize\"
  -l LANG, --language LANG
                        output a snippet in programming language LANG, choices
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
#[derive(Debug, PartialEq)]
pub(crate) struct Args {
    /// At least one. Kept as given, so that a name that is not valid
    /// Unicode still opens the file.
    pub(crate) filenames: Vec<OsString>,
    /// `None` when absent or empty: Python tests `if args.outfile`.
    pub(crate) outfile: Option<String>,
    pub(crate) inplace: bool,
    pub(crate) keyword_case: Option<Case>,
    pub(crate) identifier_case: Option<Case>,
    pub(crate) output_format: Option<OutputLanguage>,
    pub(crate) strip_comments: bool,
    pub(crate) reindent: bool,
    pub(crate) indent_width: i64,
    pub(crate) indent_after_first: bool,
    pub(crate) indent_columns: bool,
    pub(crate) reindent_aligned: bool,
    pub(crate) use_space_around_operators: bool,
    pub(crate) wrap_after: i64,
    pub(crate) comma_first: bool,
    pub(crate) compact: bool,
    pub(crate) encoding: String,
}

impl Default for Args {
    fn default() -> Args {
        Args {
            filenames: Vec::new(),
            outfile: None,
            inplace: false,
            keyword_case: None,
            identifier_case: None,
            output_format: None,
            strip_comments: false,
            reindent: false,
            indent_width: 2,
            indent_after_first: false,
            indent_columns: false,
            reindent_aligned: false,
            use_space_around_operators: false,
            wrap_after: 0,
            comma_first: false,
            compact: false,
            encoding: "utf-8".into(),
        }
    }
}

/// Why parsing ended without arguments to run with.
#[derive(Debug, PartialEq)]
pub(crate) enum Stop {
    /// `-h` / `--help`: print the help text, exit 0.
    Help,
    /// `--version`: print the version, exit 0.
    Version,
    /// A usage error: print the usage line and this message, exit 2.
    Usage(String),
}

/// One argparse action (one `add_argument` call).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Help,
    Outfile,
    InPlace,
    Version,
    Keywords,
    Identifiers,
    Language,
    StripComments,
    Reindent,
    IndentWidth,
    IndentAfterFirst,
    IndentColumns,
    ReindentAligned,
    SpaceAroundOperators,
    WrapAfter,
    CommaFirst,
    Compact,
    Encoding,
}

/// The option strings in the order argparse registers them. The order
/// shows in the "ambiguous option" message.
const OPTION_STRINGS: &[(&str, Action)] = &[
    ("-h", Action::Help),
    ("--help", Action::Help),
    ("-o", Action::Outfile),
    ("--outfile", Action::Outfile),
    ("--in-place", Action::InPlace),
    ("--version", Action::Version),
    ("-k", Action::Keywords),
    ("--keywords", Action::Keywords),
    ("-i", Action::Identifiers),
    ("--identifiers", Action::Identifiers),
    ("-l", Action::Language),
    ("--language", Action::Language),
    ("--strip-comments", Action::StripComments),
    ("-r", Action::Reindent),
    ("--reindent", Action::Reindent),
    ("--indent_width", Action::IndentWidth),
    ("--indent_after_first", Action::IndentAfterFirst),
    ("--indent_columns", Action::IndentColumns),
    ("-a", Action::ReindentAligned),
    ("--reindent_aligned", Action::ReindentAligned),
    ("-s", Action::SpaceAroundOperators),
    ("--use_space_around_operators", Action::SpaceAroundOperators),
    ("--wrap_after", Action::WrapAfter),
    ("--comma_first", Action::CommaFirst),
    ("--compact", Action::Compact),
    ("--encoding", Action::Encoding),
];

impl Action {
    /// Whether the option takes one value (argparse `nargs=None`) or none.
    fn takes_value(self) -> bool {
        matches!(
            self,
            Action::Outfile
                | Action::Keywords
                | Action::Identifiers
                | Action::Language
                | Action::IndentWidth
                | Action::WrapAfter
                | Action::CommaFirst
                | Action::Compact
                | Action::Encoding
        )
    }

    /// The name argparse uses in messages: all option strings, `/`-joined.
    fn name(self) -> String {
        let names: Vec<&str> = OPTION_STRINGS.iter().filter(|(_, a)| *a == self).map(|(s, _)| *s).collect();
        names.join("/")
    }

    /// An `ArgumentError` for this action.
    fn error(self, message: &str) -> Stop {
        Stop::Usage(format!("argument {}: {message}", self.name()))
    }
}

fn action_for(option_string: &str) -> Option<Action> {
    OPTION_STRINGS.iter().find(|(s, _)| *s == option_string).map(|(_, a)| *a)
}

/// One reading of an argument as an option: the action (`None` for an
/// unknown option), the option string, the separator between it and the
/// attached value (`"="`, or `""` for `-kupper`), and the attached value.
#[derive(Clone, Debug)]
struct OptionTuple {
    action: Option<Action>,
    option_string: String,
    sep: Option<&'static str>,
    explicit_arg: Option<String>,
}

/// Python's `str.partition('=')`: head, whether `=` was found, tail.
fn partition_eq(s: &str) -> (&str, bool, &str) {
    match s.split_once('=') {
        Some((head, tail)) => (head, true, tail),
        None => (s, false, ""),
    }
}

/// Python's `\d` for one char: any Unicode decimal digit, and its value.
fn decimal_digit(c: char) -> Option<u32> {
    if c.is_ascii() {
        return c.to_digit(10);
    }
    let c = c as u32;
    DECIMAL_ZEROS.iter().find(|&&zero| (zero..zero + 10).contains(&c)).map(|zero| c - zero)
}

/// argparse's `_negative_number_matcher`, `^-\d+$|^-\d*\.\d+$`. `$` also
/// matches before one trailing newline.
fn looks_like_negative_number(arg: &str) -> bool {
    let arg = arg.strip_suffix('\n').unwrap_or(arg);
    let Some(rest) = arg.strip_prefix('-') else { return false };
    let all_digits = |s: &str| s.chars().all(|c| decimal_digit(c).is_some());
    if !rest.is_empty() && all_digits(rest) {
        return true;
    }
    match rest.split_once('.') {
        Some((whole, fraction)) => all_digits(whole) && !fraction.is_empty() && all_digits(fraction),
        None => false,
    }
}

/// `ArgumentParser._get_option_tuples`: readings of an argument that is not
/// an option string itself, as an abbreviated long option or as a short
/// option with an attached value.
fn option_tuples(arg: &str) -> Vec<OptionTuple> {
    let mut result = Vec::new();
    let (prefix, has_sep, tail) = partition_eq(arg);
    let (sep, explicit_arg) = if has_sep { (Some("="), Some(tail.to_string())) } else { (None, None) };
    let mut chars = arg.char_indices();
    let second = chars.nth(1).map(|(_, c)| c);
    if second == Some('-') {
        for (option_string, action) in OPTION_STRINGS {
            if option_string.starts_with(prefix) {
                result.push(OptionTuple {
                    action: Some(*action),
                    option_string: option_string.to_string(),
                    sep,
                    explicit_arg: explicit_arg.clone(),
                });
            }
        }
    } else {
        // The first two chars, and what follows them.
        let split = chars.next().map_or(arg.len(), |(i, _)| i);
        let (short_prefix, short_explicit_arg) = arg.split_at(split);
        for (option_string, action) in OPTION_STRINGS {
            if *option_string == short_prefix {
                result.push(OptionTuple {
                    action: Some(*action),
                    option_string: option_string.to_string(),
                    sep: Some(""),
                    explicit_arg: Some(short_explicit_arg.to_string()),
                });
            } else if option_string.starts_with(prefix) {
                result.push(OptionTuple {
                    action: Some(*action),
                    option_string: option_string.to_string(),
                    sep,
                    explicit_arg: explicit_arg.clone(),
                });
            }
        }
    }
    result
}

/// `ArgumentParser._parse_optional`: `None` when the argument is a plain
/// one (a positional or an option's value), else its readings as an option.
fn parse_optional(arg: &str) -> Option<Vec<OptionTuple>> {
    if !arg.starts_with('-') {
        return None;
    }
    let tuple = |action, option_string: &str, sep, explicit_arg| OptionTuple {
        action,
        option_string: option_string.to_string(),
        sep,
        explicit_arg,
    };
    if let Some(action) = action_for(arg) {
        return Some(vec![tuple(Some(action), arg, None, None)]);
    }
    // A lone "-" is plain: it stands for stdin.
    if arg.len() == 1 {
        return None;
    }
    let (option_string, has_sep, explicit_arg) = partition_eq(arg);
    if has_sep {
        if let Some(action) = action_for(option_string) {
            return Some(vec![tuple(Some(action), option_string, Some("="), Some(explicit_arg.to_string()))]);
        }
    }
    let tuples = option_tuples(arg);
    if !tuples.is_empty() {
        return Some(tuples);
    }
    // No option of this parser looks like a negative number, so anything
    // that does is plain. So is anything with a space in it.
    if looks_like_negative_number(arg) || arg.contains(' ') {
        return None;
    }
    Some(vec![tuple(None, arg, None, None)])
}

/// Python's `repr()` of a string, as `%r` prints it in argparse messages.
///
/// Exact for ASCII. Outside ASCII, control and space characters are
/// escaped as Python does; other characters Python counts as non-printable
/// (format characters, unassigned code points) are written as they are.
pub(crate) fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            ' '..='~' => out.push(c),
            c if c.is_ascii() || c.is_control() || c.is_whitespace() => match c as u32 {
                n @ 0..=0xFF => out.push_str(&format!("\\x{n:02x}")),
                n @ 0x100..=0xFFFF => out.push_str(&format!("\\u{n:04x}")),
                n => out.push_str(&format!("\\U{n:08x}")),
            },
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// The characters `int()` strips from both ends of its argument.
fn is_int_space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r'
            | ' '
            | '\u{85}'
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

/// Python's `int(s)`: optional whitespace around, an optional sign, then
/// decimal digits (of any script) with single underscores between them.
/// `None` where Python raises `ValueError`.
///
/// Python integers have no upper bound; values outside `i64` saturate.
pub(crate) fn py_int(s: &str) -> Option<i64> {
    /// CPython's default `sys.int_info.default_max_str_digits`.
    const MAX_DIGITS: usize = 4300;
    let s = s.trim_matches(is_int_space);
    let (negative, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let mut value: i64 = 0;
    let mut count = 0usize;
    let mut after_digit = false;
    for c in digits.chars() {
        if c == '_' {
            if !after_digit {
                return None;
            }
            after_digit = false;
            continue;
        }
        let d = i64::from(decimal_digit(c)?);
        value = value.saturating_mul(10);
        value = if negative { value.saturating_sub(d) } else { value.saturating_add(d) };
        count += 1;
        after_digit = true;
    }
    (after_digit && count <= MAX_DIGITS).then_some(value)
}

fn parse_case(action: Action, value: &str) -> Result<Case, Stop> {
    match value {
        "upper" => Ok(Case::Upper),
        "lower" => Ok(Case::Lower),
        "capitalize" => Ok(Case::Capitalize),
        _ => Err(action.error(&format!("invalid choice: {} (choose from upper, lower, capitalize)", py_repr(value)))),
    }
}

fn parse_int(action: Action, value: &str) -> Result<i64, Stop> {
    py_int(value).ok_or_else(|| action.error(&format!("invalid int value: {}", py_repr(value))))
}

/// The value of an option: the string, and whether the argument it came
/// from was valid Unicode.
struct Value<'a> {
    text: &'a str,
    valid: bool,
}

/// `take_action`: convert the value and store it.
fn take_action(args: &mut Args, action: Action, value: Option<Value>) -> Result<(), Stop> {
    let v = match value {
        Some(Value { text, valid: true }) => text,
        // Python decodes such arguments with surrogate escapes and carries
        // on; a Rust string cannot hold them.
        Some(Value { text, valid: false }) => {
            return Err(action.error(&format!("value is not valid Unicode: {}", py_repr(text))));
        }
        None => "",
    };
    match action {
        Action::Help => return Err(Stop::Help),
        Action::Version => return Err(Stop::Version),
        Action::Outfile => args.outfile = (!v.is_empty()).then(|| v.to_string()),
        Action::InPlace => args.inplace = true,
        Action::Keywords => args.keyword_case = Some(parse_case(action, v)?),
        Action::Identifiers => args.identifier_case = Some(parse_case(action, v)?),
        Action::Language => {
            args.output_format = Some(match v {
                "python" => OutputLanguage::Python,
                "php" => OutputLanguage::Php,
                _ => {
                    return Err(action.error(&format!("invalid choice: {} (choose from python, php)", py_repr(v))));
                }
            })
        }
        Action::StripComments => args.strip_comments = true,
        Action::Reindent => args.reindent = true,
        Action::IndentWidth => args.indent_width = parse_int(action, v)?,
        Action::IndentAfterFirst => args.indent_after_first = true,
        Action::IndentColumns => args.indent_columns = true,
        Action::ReindentAligned => args.reindent_aligned = true,
        Action::SpaceAroundOperators => args.use_space_around_operators = true,
        Action::WrapAfter => args.wrap_after = parse_int(action, v)?,
        // argparse `type=bool`: any non-empty string is true.
        Action::CommaFirst => args.comma_first = !v.is_empty(),
        Action::Compact => args.compact = !v.is_empty(),
        Action::Encoding => args.encoding = v.to_string(),
    }
    Ok(())
}

/// How each argument was classified.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pattern {
    /// An option, known or not.
    Option,
    /// A plain argument.
    Arg,
    /// The first `--`.
    DoubleDash,
}

struct Parser {
    /// The arguments as given.
    raw: Vec<OsString>,
    /// The arguments as text; lossy where `valid` is false.
    strings: Vec<String>,
    valid: Vec<bool>,
    pattern: Vec<Pattern>,
    /// For each `Pattern::Option` argument, its readings.
    options: Vec<Option<Vec<OptionTuple>>>,
    args: Args,
    /// Whether the positional `filename` has been consumed.
    seen_filename: bool,
    /// Unrecognized arguments.
    extras: Vec<String>,
}

impl Parser {
    fn new(raw: Vec<OsString>) -> Parser {
        let strings: Vec<String> = raw.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let valid = raw.iter().map(|a| a.to_str().is_some()).collect();
        let mut pattern = Vec::with_capacity(raw.len());
        let mut options = Vec::with_capacity(raw.len());
        let mut after_double_dash = false;
        for arg in &strings {
            let (p, tuples) = if after_double_dash {
                (Pattern::Arg, None)
            } else if arg == "--" {
                after_double_dash = true;
                (Pattern::DoubleDash, None)
            } else {
                match parse_optional(arg) {
                    Some(tuples) => (Pattern::Option, Some(tuples)),
                    None => (Pattern::Arg, None),
                }
            };
            pattern.push(p);
            options.push(tuples);
        }
        Parser {
            raw,
            strings,
            valid,
            pattern,
            options,
            args: Args::default(),
            seen_filename: false,
            extras: Vec::new(),
        }
    }

    /// `consume_optional`: handle the option at `start`. Returns the index
    /// after the option and, if it took one from the next argument, its
    /// value.
    fn consume_optional(&mut self, start: usize) -> Result<usize, Stop> {
        let tuples = self.options[start].clone().unwrap_or_default();
        if tuples.len() > 1 {
            let matches: Vec<&str> = tuples.iter().map(|t| t.option_string.as_str()).collect();
            return Err(Stop::Usage(format!(
                "ambiguous option: {} could match {}",
                self.strings[start],
                matches.join(", ")
            )));
        }
        let Some(OptionTuple { mut action, mut option_string, mut sep, mut explicit_arg }) = tuples.into_iter().next()
        else {
            return Ok(start + 1);
        };

        // Actions found in this one argument (`-rs` is `-r -s`), with the
        // index of the argument their value comes from.
        let mut found: Vec<(Action, Option<(String, usize)>)> = Vec::new();
        let stop;
        loop {
            let Some(act) = action else {
                self.extras.push(self.strings[start].clone());
                return Ok(start + 1);
            };
            match explicit_arg.take() {
                Some(explicit) => {
                    let single_dash = option_string.chars().nth(1) != Some('-');
                    if !act.takes_value() && single_dash && !explicit.is_empty() {
                        // A flag in a group of short options: the rest of
                        // the argument is more short options.
                        if sep == Some("=") || explicit.starts_with('-') {
                            return Err(act.error(&format!("ignored explicit argument {}", py_repr(&explicit))));
                        }
                        found.push((act, None));
                        let mut rest = explicit.chars();
                        let next: String = rest.next().into_iter().collect();
                        let rest = rest.as_str();
                        option_string = format!("-{next}");
                        match action_for(&option_string) {
                            Some(next_action) => {
                                action = Some(next_action);
                                (sep, explicit_arg) = match rest.strip_prefix('=') {
                                    _ if rest.is_empty() => (None, None),
                                    Some(value) => (Some("="), Some(value.to_string())),
                                    None => (Some(""), Some(rest.to_string())),
                                };
                            }
                            None => {
                                self.extras.push(format!("-{explicit}"));
                                stop = start + 1;
                                break;
                            }
                        }
                    } else if act.takes_value() {
                        found.push((act, Some((explicit, start))));
                        stop = start + 1;
                        break;
                    } else {
                        return Err(act.error(&format!("ignored explicit argument {}", py_repr(&explicit))));
                    }
                }
                None => {
                    // The value, if the option takes one, is the next
                    // argument, and it has to be a plain one.
                    if act.takes_value() {
                        if self.pattern.get(start + 1) != Some(&Pattern::Arg) {
                            return Err(act.error("expected one argument"));
                        }
                        found.push((act, Some((self.strings[start + 1].clone(), start + 1))));
                        stop = start + 2;
                    } else {
                        found.push((act, None));
                        stop = start + 1;
                    }
                    break;
                }
            }
        }
        for (act, value) in found {
            let value = value.as_ref().map(|(text, index)| Value { text, valid: self.valid[*index] });
            take_action(&mut self.args, act, value)?;
        }
        Ok(stop)
    }

    /// `consume_positionals`: give `filename` (`nargs='+'`) the run of
    /// plain arguments at `start`, if it has none yet. Returns the index
    /// after what was consumed.
    fn consume_positionals(&mut self, start: usize) -> usize {
        if self.seen_filename {
            return start;
        }
        // The pattern `-*A[A-]*`.
        let mut first = start;
        while self.pattern.get(first) == Some(&Pattern::DoubleDash) {
            first += 1;
        }
        if self.pattern.get(first) != Some(&Pattern::Arg) {
            return start;
        }
        let mut end = first + 1;
        while matches!(self.pattern.get(end), Some(Pattern::Arg | Pattern::DoubleDash)) {
            end += 1;
        }
        for i in start..end {
            if self.pattern[i] != Pattern::DoubleDash {
                self.args.filenames.push(self.raw[i].clone());
            }
        }
        self.seen_filename = true;
        end
    }

    fn run(mut self) -> Result<Args, Stop> {
        let option_indices: Vec<usize> = (0..self.strings.len()).filter(|&i| self.options[i].is_some()).collect();
        let mut start = 0;
        // Positionals and options alternately, up to the last option.
        while let Some(&next_option) = option_indices.iter().find(|&&i| i >= start) {
            if start != next_option {
                let end = self.consume_positionals(start);
                if end > start {
                    start = end;
                    continue;
                }
            }
            if start != next_option {
                // Plain arguments that no positional took.
                self.extras.extend(self.strings[start..next_option].iter().cloned());
                start = next_option;
            }
            start = self.consume_optional(start)?;
        }
        let stop = self.consume_positionals(start);
        self.extras.extend(self.strings[stop..].iter().cloned());

        if !self.seen_filename {
            return Err(Stop::Usage("the following arguments are required: filename".into()));
        }
        if !self.extras.is_empty() {
            return Err(Stop::Usage(format!("unrecognized arguments: {}", self.extras.join(" "))));
        }
        Ok(self.args)
    }
}

/// Parse the arguments after the program name.
pub(crate) fn parse_args(argv: Vec<OsString>) -> Result<Args, Stop> {
    Parser::new(argv).run()
}
