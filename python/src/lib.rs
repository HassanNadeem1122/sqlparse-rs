//! The `sqlparse_rust` Python package: `split`, `format` and `parse` with
//! the call signatures, defaults and errors of python-sqlparse 0.6.1.
//!
//! The SQL work happens in the `sqlparse_rs` library. This file only
//! turns Python arguments into Rust ones, and it follows Python's own
//! rules while doing so: `sqlparse/formatter.py` `validate_options` decides
//! what a valid option is with `in [True, False]` and `int(...)`, so the
//! checks below ask the interpreter the same questions in the same order
//! and raise with the same messages.

use pyo3::exceptions::{PyException, PyNotImplementedError, PyTypeError, PyUnicodeDecodeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBool, PyBytes, PyDict, PyInt, PyList, PyString, PyTuple};
use pyo3::{create_exception, intern};

mod tree;

use sqlparse_rs::{Case, FilterStack, FormatOptions, Lexer, OutputLanguage, SqlParseError, TokenType};

create_exception!(sqlparse_rust.exceptions, SQLParseError, PyException, "Base class for exceptions in this module.");

/// Largest integer option handed to the library. Python integers have no
/// upper bound; anything above this acts the same as this on any SQL
/// that fits in memory, and it keeps the library's arithmetic in range.
const INT_CAP: i64 = i32::MAX as i64;

fn to_py_err(e: SqlParseError) -> PyErr {
    match e {
        // Python: a bare `raise NotImplementedError` (right_margin).
        SqlParseError::NotImplemented(_) => PyNotImplementedError::new_err(()),
        e => SQLParseError::new_err(e.to_string()),
    }
}

/// `repr(value)` for an error message.
fn repr(value: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(value.repr()?.to_string_lossy().into_owned())
}

/// The text Python's lexer would read from `sql` (`Lexer.get_tokens`): a
/// str as it is, a text stream's contents, or bytes decoded with
/// `encoding`, falling back from UTF-8 to `unicode-escape` without one.
fn text<'py>(sql: &Bound<'py, PyAny>, encoding: Option<&Bound<'py, PyAny>>) -> PyResult<Bound<'py, PyString>> {
    if let Ok(s) = sql.cast_exact::<PyString>() {
        return Ok(s.clone());
    }
    let py = sql.py();
    static TEXT_IO_BASE: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
    let text_io_base =
        TEXT_IO_BASE.get_or_try_init(py, || py.import("io")?.getattr("TextIOBase").map(Bound::unbind))?;
    let mut obj = sql.clone();
    if obj.is_instance(text_io_base.bind(py))? {
        obj = obj.call_method0(intern!(py, "read"))?;
    }
    let obj = match obj.cast_into::<PyString>() {
        Ok(s) => return Ok(s),
        Err(e) => e.into_inner(),
    };
    if !obj.is_instance_of::<PyBytes>() {
        return Err(PyTypeError::new_err(format!(
            "Expected text or file-like object, got {}",
            repr(obj.get_type().as_any())?
        )));
    }
    let decode = intern!(py, "decode");
    let decoded = match encoding {
        Some(enc) if enc.is_truthy()? => obj.call_method1(decode, (enc,))?,
        _ => match obj.call_method1(decode, ("utf-8",)) {
            Err(e) if e.is_instance_of::<PyUnicodeDecodeError>(py) => obj.call_method1(decode, ("unicode-escape",))?,
            other => other?,
        },
    };
    Ok(decoded.cast_into::<PyString>()?)
}

/// Python's `value in (True, False)`. It is how `validate_options` tests
/// a boolean option, so `1`, `0` and `1.0` pass and `None` does not.
fn is_bool_like(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if value.cast::<PyBool>().is_ok() {
        return Ok(true);
    }
    static BOOLS: PyOnceLock<Py<PyTuple>> = PyOnceLock::new();
    let py = value.py();
    BOOLS.get_or_try_init(py, || PyTuple::new(py, [true, false]).map(Bound::unbind))?.bind(py).contains(value)
}

/// A boolean option: `options.get(key, False)`, rejected with `message`
/// unless it is `in [True, False]`, then read by truth value.
/// `message` gets the offending value.
fn flag<'py>(
    options: &Bound<'py, PyDict>,
    key: &Bound<'py, PyString>,
    message: impl FnOnce(&Bound<'py, PyAny>) -> PyResult<String>,
) -> PyResult<bool> {
    match options.get_item(key)? {
        None => Ok(false),
        Some(value) => {
            if !is_bool_like(&value)? {
                return Err(SQLParseError::new_err(message(&value)?));
            }
            value.is_truthy()
        }
    }
}

/// Python's `value in [None, *names]` for a string option, then
/// `if options.get(key)`: the accepted value when it is true, else `None`.
/// A value that matches no name raises `message` with its repr.
fn choice<'py>(
    options: &Bound<'py, PyDict>,
    key: &Bound<'py, PyString>,
    names: &[&str],
    message: &str,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let Some(value) = options.get_item(key)? else { return Ok(None) };
    if value.is_none() {
        return Ok(None);
    }
    // A plain str is compared here. Anything else (a str subclass, an
    // object with its own __eq__) is compared by Python, as `in` would.
    let plain = plain_str(&value);
    let mut found = false;
    for name in names {
        found = match plain {
            Some(s) => s == *name,
            None => value.eq(*name)?,
        };
        if found {
            break;
        }
    }
    if !found {
        return Err(SQLParseError::new_err(format!("{message}{}", repr(&value)?)));
    }
    Ok(if value.is_truthy()? { Some(value) } else { None })
}

/// The text of `value` if it is exactly a `str` (not a subclass) that
/// UTF-8 can hold.
fn plain_str<'a>(value: &'a Bound<'_, PyAny>) -> Option<&'a str> {
    value.cast_exact::<PyString>().ok().and_then(|s| s.to_str().ok())
}

/// What `_CaseFilter(case)` does with a value `choice` accepted:
/// `getattr(str, case)`.
fn case(value: Option<Bound<'_, PyAny>>) -> PyResult<Option<Case>> {
    let Some(value) = value else { return Ok(None) };
    if let Some(s) = plain_str(&value) {
        return Ok(Case::parse(s));
    }
    // Not a plain str: run Python's statement, so that an object which is
    // only equal to 'upper' raises the TypeError it raises there.
    let py = value.py();
    py.import("builtins")?.getattr("getattr")?.call1((py.get_type::<PyString>(), &value))?;
    Ok(Case::parse(value.cast::<PyString>()?.to_str()?))
}

/// What `build_filter_stack` does with an accepted `output_format`:
/// `frmt.lower()` compared with 'php' and 'python'.
fn output_language(value: Option<Bound<'_, PyAny>>) -> PyResult<Option<OutputLanguage>> {
    let Some(value) = value else { return Ok(None) };
    let lowered = match plain_str(&value) {
        // `choice` accepted it, so it is already one of the lower-case names.
        Some(s) => return Ok(language(s)),
        None => value.call_method0(intern!(value.py(), "lower"))?,
    };
    Ok(if lowered.eq("php")? {
        Some(OutputLanguage::Php)
    } else if lowered.eq("python")? {
        Some(OutputLanguage::Python)
    } else {
        None
    })
}

fn language(name: &str) -> Option<OutputLanguage> {
    match name {
        "php" => Some(OutputLanguage::Php),
        "python" => Some(OutputLanguage::Python),
        _ => None,
    }
}

/// Python's `int(value)`. `Ok(None)` stands for the `TypeError` or
/// `ValueError` that `validate_options` turns into its own message; any
/// other exception passes through, as it does in Python.
fn int<'py>(value: &Bound<'py, PyAny>) -> PyResult<Option<Bound<'py, PyInt>>> {
    if let Ok(i) = value.cast_exact::<PyInt>() {
        return Ok(Some(i.clone()));
    }
    let py = value.py();
    match py.get_type::<PyInt>().call1((value,)) {
        Ok(i) => Ok(Some(i.cast_into::<PyInt>()?)),
        Err(e) if e.is_instance_of::<PyTypeError>(py) || e.is_instance_of::<PyValueError>(py) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A Python int as an `i64`, with values outside `-INT_CAP..=INT_CAP`
/// moved to the nearest end. Every bound `validate_options` tests is far
/// inside that range.
fn clamp(value: &Bound<'_, PyInt>) -> PyResult<i64> {
    match value.extract::<i64>() {
        Ok(n) => Ok(n.clamp(-INT_CAP, INT_CAP)),
        // Too big for an i64.
        Err(_) => Ok(if value.lt(0)? { -INT_CAP } else { INT_CAP }),
    }
}

/// The result of `validate_options`.
#[derive(Default)]
struct Validated<'py> {
    options: FormatOptions,
    /// A `truncate_char` that is not a str. Python accepts it and fails
    /// only when it cuts a string, inside `''.join(...)`.
    odd_truncate_char: Option<Bound<'py, PyAny>>,
}

/// `sqlparse.formatter.validate_options`, check for check and in the same
/// order, so that the first invalid option reported is the same one.
/// Unknown options are ignored, as they are in Python.
fn validate<'py>(options: &Bound<'py, PyDict>) -> PyResult<Validated<'py>> {
    let py = options.py();
    let mut o = FormatOptions::default();
    let mut odd_truncate_char = None;
    let invalid =
        |name: &'static str| move |v: &Bound<'py, PyAny>| Ok(format!("Invalid value for {name}: {}", repr(v)?));
    let fixed = |message: &'static str| move |_: &Bound<'py, PyAny>| Ok(message.to_string());
    const CASES: [&str; 3] = ["upper", "lower", "capitalize"];

    o.keyword_case = case(choice(options, intern!(py, "keyword_case"), &CASES, "Invalid value for keyword_case: ")?)?;
    o.identifier_case =
        case(choice(options, intern!(py, "identifier_case"), &CASES, "Invalid value for identifier_case: ")?)?;
    o.output_format = output_language(choice(
        options,
        intern!(py, "output_format"),
        &["sql", "python", "php"],
        "Unknown output format: ",
    )?)?;
    o.strip_comments = flag(options, intern!(py, "strip_comments"), invalid("strip_comments"))?;
    o.use_space_around_operators =
        flag(options, intern!(py, "use_space_around_operators"), invalid("use_space_around_operators"))?;
    o.strip_whitespace = flag(options, intern!(py, "strip_whitespace"), invalid("strip_whitespace"))?;

    if let Some(value) = options.get_item(intern!(py, "truncate_strings"))?.filter(|v| !v.is_none()) {
        let Some(n) = int(&value)? else {
            return Err(SQLParseError::new_err(format!("Invalid value for truncate_strings: {}", repr(&value)?)));
        };
        if clamp(&n)? <= 1 {
            return Err(SQLParseError::new_err(format!("Invalid value for truncate_strings: {}", repr(n.as_any())?)));
        }
        o.truncate_strings = Some(clamp(&n)? as usize);
        // options.get('truncate_char', '[...]'): any object, None included.
        if let Some(chr) = options.get_item(intern!(py, "truncate_char"))? {
            match chr.cast::<PyString>() {
                Ok(s) => o.truncate_char = Some(s.to_str()?.to_string()),
                Err(_) => odd_truncate_char = Some(chr),
            }
        }
    }

    o.indent_columns = flag(options, intern!(py, "indent_columns"), invalid("indent_columns"))?;
    // indent_columns sets options['reindent'] = True before it is read.
    let reindent = if o.indent_columns { None } else { options.get_item(intern!(py, "reindent"))? };
    o.reindent = match &reindent {
        None => o.indent_columns,
        Some(value) => {
            if !is_bool_like(value)? {
                return Err(SQLParseError::new_err(format!("Invalid value for reindent: {}", repr(value)?)));
            }
            value.is_truthy()?
        }
    };
    // Python's message for a bad reindent_aligned shows the value of
    // `reindent`, not of `reindent_aligned`. The message is part of the
    // behaviour, so this does the same.
    o.reindent_aligned = flag(options, intern!(py, "reindent_aligned"), |_| {
        let shown = match &reindent {
            Some(value) => repr(value)?,
            None if o.indent_columns => "True".to_string(),
            None => "False".to_string(),
        };
        Ok(format!("Invalid value for reindent_aligned: {shown}"))
    })?;
    o.indent_after_first = flag(options, intern!(py, "indent_after_first"), invalid("indent_after_first"))?;
    o.indent_tabs = flag(options, intern!(py, "indent_tabs"), invalid("indent_tabs"))?;

    if let Some(value) = options.get_item(intern!(py, "indent_width"))? {
        let Some(n) = int(&value)? else {
            return Err(SQLParseError::new_err("indent_width requires an integer"));
        };
        let n = clamp(&n)?;
        if n < 1 {
            return Err(SQLParseError::new_err("indent_width requires a positive integer"));
        }
        o.indent_width = Some(n as usize);
    }
    if let Some(value) = options.get_item(intern!(py, "wrap_after"))? {
        let Some(n) = int(&value)? else {
            return Err(SQLParseError::new_err("wrap_after requires an integer"));
        };
        let n = clamp(&n)?;
        if n < 0 {
            return Err(SQLParseError::new_err("wrap_after requires a positive integer"));
        }
        o.wrap_after = n as usize;
    }
    o.comma_first = flag(options, intern!(py, "comma_first"), fixed("comma_first requires a boolean value"))?;
    o.compact = flag(options, intern!(py, "compact"), fixed("compact requires a boolean value"))?;

    if let Some(value) = options.get_item(intern!(py, "right_margin"))?.filter(|v| !v.is_none()) {
        let Some(n) = int(&value)? else {
            return Err(SQLParseError::new_err("right_margin requires an integer"));
        };
        let n = clamp(&n)?;
        if n < 10 {
            return Err(SQLParseError::new_err("right_margin requires an integer > 10"));
        }
        o.right_margin = Some(n as usize);
    }
    Ok(Validated { options: o, odd_truncate_char })
}

/// Whether `TruncateStringFilter` would cut a string in `sql` at `width`
/// (the same test as the filter in `sqlparse_rs::filters`).
fn truncates(sql: &str, width: usize) -> bool {
    sqlparse_rs::tokenize(sql).into_iter().any(|(ttype, value)| {
        let quotes = if value.starts_with("''") { 4 } else { 2 };
        ttype == TokenType::StringSingle && value.chars().count().saturating_sub(quotes) > width
    })
}

/// Split *sql* into single statements.
///
/// :param sql: A string containing one or more SQL statements.
/// :param encoding: The encoding of the statement, used when *sql* is bytes (optional).
/// :param strip_semicolon: If True, remove trailing semicolons (default: False).
/// :returns: A list of strings.
#[pyfunction]
#[pyo3(signature = (sql, encoding=None, strip_semicolon=None), text_signature = "(sql, encoding=None, strip_semicolon=False)")]
fn split<'py>(
    py: Python<'py>,
    sql: &Bound<'py, PyAny>,
    encoding: Option<&Bound<'py, PyAny>>,
    strip_semicolon: Option<&Bound<'py, PyAny>>,
) -> PyResult<Vec<String>> {
    let strip_semicolon = match strip_semicolon {
        Some(value) => value.is_truthy()?,
        None => false,
    };
    let sql = text(sql, encoding)?;
    let sql = sql.to_str()?;
    Ok(py.detach(|| sqlparse_rs::split_with(Lexer::default_instance(), sql, strip_semicolon)))
}

/// Format *sql* according to *options*.
///
/// The options are those of python-sqlparse 0.6.1: keyword_case,
/// identifier_case, output_format, strip_comments,
/// use_space_around_operators, strip_whitespace, truncate_strings,
/// truncate_char, reindent, reindent_aligned, indent_columns,
/// indent_after_first, indent_tabs, indent_width, wrap_after, comma_first
/// and compact. Invalid values raise SQLParseError.
///
/// :param encoding: The encoding of the statement, used when *sql* is bytes (optional).
/// :returns: The formatted SQL statement as string.
#[pyfunction]
#[pyo3(signature = (sql, encoding=None, **options))]
fn format<'py>(
    py: Python<'py>,
    sql: &Bound<'py, PyAny>,
    encoding: Option<&Bound<'py, PyAny>>,
    options: Option<&Bound<'py, PyDict>>,
) -> PyResult<String> {
    let validated = match options {
        Some(options) => validate(options)?,
        None => Validated::default(),
    };
    let sql = text(sql, encoding)?;
    let sql = sql.to_str()?;
    let result = py.detach(|| sqlparse_rs::format(sql, &validated.options)).map_err(to_py_err)?;
    if let (Some(chr), Some(width)) = (&validated.odd_truncate_char, validated.options.truncate_strings) {
        if py.detach(|| truncates(sql, width)) {
            // The same statement as Python's filter, for the same TypeError.
            intern!(py, "").call_method1(intern!(py, "join"), (("'", "", chr, "'"),))?;
        }
    }
    Ok(result)
}

/// The statements of *sql* as python-sqlparse's own objects, and the error
/// that ended the parse, or None.
///
/// Python parses a statement at a time, so its generator yields the
/// statements before a bad one and raises then. Returning both parts lets
/// `parsestream` do the same.
#[pyfunction]
#[pyo3(signature = (sql, encoding=None))]
fn parse_statements<'py>(
    py: Python<'py>,
    sql: &Bound<'py, PyAny>,
    encoding: Option<&Bound<'py, PyAny>>,
) -> PyResult<(Bound<'py, PyList>, Option<PyErr>)> {
    let classes = tree::Classes::get(py)?;
    let sql = text(sql, encoding)?;
    let sql = sql.to_str()?;
    let (statements, result) = py.detach(|| {
        let mut stack = FilterStack::new();
        stack.enable_grouping();
        let mut statements = Vec::new();
        let result = stack.run(Lexer::default_instance(), sql, |statement| {
            statements.push(statement);
            Ok(())
        });
        (statements, result)
    });
    let list = PyList::empty(py);
    for statement in statements {
        list.append(classes.build(py, &statement)?)?;
    }
    Ok((list, result.err().map(to_py_err)))
}

/// The compiled half of the `sqlparse_rust` package. Import `sqlparse_rust`.
#[pymodule]
mod _native {
    #[pymodule_export]
    use super::{format, parse_statements, split, SQLParseError};

    /// The python-sqlparse release whose behaviour this module reproduces.
    #[pymodule_export]
    const PYTHON_SQLPARSE_VERSION: &str = sqlparse_rs::PYTHON_VERSION;

    #[pymodule_export]
    #[allow(non_upper_case_globals)]
    const __version__: &str = env!("CARGO_PKG_VERSION");
}
