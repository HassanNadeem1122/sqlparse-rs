//! `sqlformat`: command-line front end, a port of `sqlparse/cli.py`.
//!
//! Options, messages and exit codes follow the Python tool (which uses
//! argparse): usage errors exit with 2, formatting errors with 1.
//!
//! * `args`: the command line, parsed the way argparse parses it.
//! * `codec`: `--encoding`, with Python's codec names and tables.
//! * `codec_data`: generated from Python by `tools/gen_codecs.py`.

mod args;
mod codec;
mod codec_data;

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU32, Ordering};

use sqlparse_rs::FormatOptions;

use args::{Args, Stop};
use codec::Codec;

/// The largest `--indent_width` accepted when reindenting. Python has no
/// limit and runs out of memory on a huge width; the library would abort
/// the same way.
const MAX_INDENT_WIDTH: i64 = 10_000;

/// `--wrap_after` values above this are read as this. Python accepts any
/// value, and one this large already means "never wrap": no line is longer.
const MAX_WRAP_AFTER: i64 = i32::MAX as i64;

/// Write to stdout and flush. All output goes through here or [`error`],
/// so a closed pipe is an `Err` to handle and never a panic.
fn write_stdout(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

/// Write a line to stderr. There is nowhere to report a failure to.
fn write_stderr(line: &str) {
    let _ = writeln!(io::stderr().lock(), "{line}");
}

fn error(msg: &str) -> u8 {
    write_stderr(&format!("[ERROR] {msg}"));
    1
}

fn format_opts(args: &Args) -> Result<FormatOptions, String> {
    if args.indent_width < 1 {
        return Err("indent_width requires a positive integer".into());
    }
    if args.wrap_after < 0 {
        return Err("wrap_after requires a positive integer".into());
    }
    // Only reindenting uses the width (`--indent_columns` turns it on).
    // Without it any width is accepted, as in Python.
    if args.indent_width > MAX_INDENT_WIDTH && (args.reindent || args.indent_columns) {
        return Err(format!("indent_width is too large (the maximum is {MAX_INDENT_WIDTH})"));
    }
    let to_usize = |n: i64| usize::try_from(n).unwrap_or(usize::MAX);
    Ok(FormatOptions {
        keyword_case: args.keyword_case,
        identifier_case: args.identifier_case,
        output_format: args.output_format,
        strip_comments: args.strip_comments,
        reindent: args.reindent,
        indent_width: Some(to_usize(args.indent_width.min(MAX_INDENT_WIDTH))),
        indent_after_first: args.indent_after_first,
        indent_columns: args.indent_columns,
        reindent_aligned: args.reindent_aligned,
        use_space_around_operators: args.use_space_around_operators,
        wrap_after: to_usize(args.wrap_after.min(MAX_WRAP_AFTER)),
        comma_first: args.comma_first,
        compact: args.compact,
        ..Default::default()
    })
}

/// Where the new content of `path` can be put by renaming a finished file
/// over it: the file to replace and, if it exists, its metadata. `None`
/// when `path` has to be written in place, as Python does: a device or a
/// pipe, a file with more than one hard link, or anything unclear.
fn replace_target(path: &Path) -> Option<(PathBuf, Option<fs::Metadata>)> {
    let link_meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Some((path.to_path_buf(), None)),
        Err(_) => return None,
    };
    // Replace the file a symlink points to, not the link.
    let (target, meta) = if link_meta.is_symlink() {
        let target = fs::canonicalize(path).ok()?;
        let meta = fs::metadata(&target).ok()?;
        (target, meta)
    } else {
        (path.to_path_buf(), link_meta)
    };
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() > 1 {
            return None;
        }
    }
    Some((target, Some(meta)))
}

/// Create a new, empty file in `dir` under a name no other file has.
fn create_temp(dir: &Path) -> io::Result<(PathBuf, fs::File)> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".sqlformat-{}-{n}.tmp", std::process::id()));
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// Whether a file created now in the same directory has the owner and
/// group of the file it would replace.
#[cfg(unix)]
fn same_owner(new: &fs::File, old: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    new.metadata().is_ok_and(|m| m.uid() == old.uid() && m.gid() == old.gid())
}

#[cfg(not(unix))]
fn same_owner(_new: &fs::File, _old: &fs::Metadata) -> bool {
    true
}

/// Write `bytes` to `path`, replacing what is there.
///
/// The bytes go to a temporary file in the same directory, which is then
/// renamed over `path`. The rename either happens or does not, so `path`
/// holds the old content or the new, never a part of it, whatever fails
/// (disk full, I/O error, the process being killed). The file keeps its
/// permissions.
///
/// Where a rename would not do what writing does, the file is written in
/// place and has no such protection: a device or pipe, a file with several
/// hard links or another owner, a directory that takes no new files.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let Some((target, old)) = replace_target(path) else {
        return fs::write(path, bytes);
    };
    if old.is_some() {
        // Refuse what Python's `open(path, "w")` refuses. A rename only
        // needs a writable directory and would replace a read-only file.
        fs::OpenOptions::new().write(true).open(&target)?;
    }
    let dir = match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let Ok((temp, mut file)) = create_temp(dir) else {
        return fs::write(path, bytes);
    };
    if old.as_ref().is_some_and(|old| !same_owner(&file, old)) {
        drop(file);
        let _ = fs::remove_file(&temp);
        return fs::write(path, bytes);
    }
    let finish = |file: &mut fs::File| -> io::Result<()> {
        file.write_all(bytes)?;
        file.flush()?;
        if let Some(old) = &old {
            file.set_permissions(old.permissions())?;
        }
        match file.sync_all() {
            // Some file systems cannot sync; the write itself succeeded.
            Err(e) if !matches!(e.kind(), io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput) => Err(e),
            _ => Ok(()),
        }
    };
    let result = finish(&mut file);
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, &target));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn process_file(filename: &OsStr, args: &Args) -> u8 {
    // For messages; lossy if the name is not valid Unicode.
    let shown = Path::new(filename).display().to_string();
    let is_stdin = filename == "-";
    if is_stdin && args.inplace {
        return error("Cannot use --in-place with stdin");
    }
    // Python opens the file first and looks the codec up second, so a
    // missing file is reported before an unknown encoding. Stdin is always
    // there: the codec comes first.
    let mut bytes = Vec::new();
    let read = if is_stdin {
        Codec::lookup(&args.encoding)
            .and_then(|codec| io::stdin().lock().read_to_end(&mut bytes).map(|_| codec).map_err(|e| e.to_string()))
    } else {
        fs::read(filename).map_err(|e| e.to_string()).and_then(|b| {
            bytes = b;
            Codec::lookup(&args.encoding)
        })
    };
    let (codec, data) = match read.and_then(|codec| codec.decode(&bytes, &args.encoding).map(|data| (codec, data))) {
        Ok(read) => read,
        Err(e) => return error(&format!("Failed to read {shown}: {e}")),
    };
    drop(bytes);

    // Format, and encode, before touching the destination: an error in
    // either leaves it as it was.
    let opts = match format_opts(args).and_then(|o| {
        sqlparse_rs::formatter::validate_options(&o).map_err(|e| e.to_string())?;
        Ok(o)
    }) {
        Ok(o) => o,
        Err(e) => return error(&format!("Invalid options: {e}")),
    };
    let s = match sqlparse_rs::format(&data, &opts) {
        Ok(s) => s,
        Err(e) => return error(&format!("Failed to format {shown}: {e}")),
    };

    let (outfile, shown_out) = if args.inplace {
        (Path::new(filename), shown)
    } else if let Some(o) = &args.outfile {
        (Path::new(o), o.clone())
    } else {
        return match write_stdout(&s) {
            Ok(()) => 0,
            // A closed pipe (`sqlformat x.sql | head`) is not an error.
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => 0,
            Err(e) => error(&format!("Failed to write output: {e}")),
        };
    };
    let bytes = match codec.encode(&s, &args.encoding) {
        Ok(b) => b,
        Err(e) => return error(&format!("Failed to write {shown_out}: {e}")),
    };
    match write_file(outfile, &bytes) {
        Ok(()) => 0,
        Err(e) => error(&format!("Failed to open {shown_out}: {e}")),
    }
}

fn main() -> ExitCode {
    let args = match args::parse_args(std::env::args_os().skip(1).collect()) {
        Ok(args) => args,
        Err(Stop::Help) => {
            let _ = write_stdout(args::HELP);
            return ExitCode::SUCCESS;
        }
        Err(Stop::Version) => {
            let _ = write_stdout(&format!("{}\n", sqlparse_rs::VERSION));
            return ExitCode::SUCCESS;
        }
        Err(Stop::Usage(msg)) => {
            write_stderr(&format!("{}\nsqlformat: error: {msg}", args::USAGE));
            return ExitCode::from(2);
        }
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
