//! Port of upstream tests/test_cli.py.
//!
//! Changed throughout: Python calls `sqlparse.cli.main([...])` in-process;
//! here the built `sqlformat` binary is run. A `main()` return value or
//! `SystemExit` code maps to the process exit status (argparse usage
//! errors: 2, `[ERROR]` messages: 1, success: 0).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use sqlparse::utils::py_strip;

fn filepath(name: &str) -> String {
    format!("{}/tests/files/{}", env!("CARGO_MANIFEST_DIR"), name)
}

/// conftest `load_file`: decode with `encoding` and strip. Also applies
/// Python text-mode universal newlines.
fn load_file_enc(path: &str, encoding: &str) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let enc = encoding_rs::Encoding::for_label(encoding.as_bytes()).expect("encoding label");
    let (text, had_errors) = enc.decode_without_bom_handling(&bytes);
    assert!(!had_errors, "{path} is not valid {encoding}");
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    py_strip(&text).to_string()
}

fn load_file(name: &str) -> String {
    load_file_enc(&filepath(name), "utf-8")
}

fn sqlformat(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sqlformat"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to run sqlformat")
}

fn sqlformat_stdin(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sqlformat"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run sqlformat");
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("terminated by signal")
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).expect("stdout is utf-8")
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).expect("stderr is utf-8")
}

/// Changed: pytest `tmpdir` -> a fresh unique directory under temp_dir().
fn tmpdir() -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "sqlparse-rs-cli-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, content: &str) -> String {
    std::fs::write(path, content).unwrap();
    path.to_str().unwrap().to_string()
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn test_cli_main_empty() {
    // Python: raises SystemExit (argparse: missing filename).
    let out = sqlformat(&[]);
    assert_eq!(code(&out), 2);
}

#[test]
fn test_parser_empty() {
    // Changed: create_parser().parse_args([]) has no separate Rust API; the
    // parser runs inside the binary, so this is the same as running it bare.
    let out = sqlformat(&[]);
    assert_eq!(code(&out), 2);
}

#[test]
fn test_main_help() {
    // Call with the --help option as a basic sanity check.
    let out = sqlformat(&["--help"]);
    assert_eq!(code(&out), 0);
}

#[test]
fn test_valid_args() {
    // test doesn't abort (Python: main() returns a value, not None)
    let path = filepath("function.sql");
    let out = sqlformat(&[&path, "-r"]);
    assert_eq!(code(&out), 0);
}

#[test]
fn test_invalid_choice() {
    let path = filepath("function.sql");
    let out = sqlformat(&[&path, "-l", "Spanish"]);
    assert_eq!(code(&out), 2);
}

#[test]
fn test_invalid_args() {
    let path = filepath("function.sql");
    let out = sqlformat(&[&path, "-r", "--indent_width", "0"]);
    assert_eq!(stderr(&out), "[ERROR] Invalid options: indent_width requires a positive integer\n");
    assert_eq!(code(&out), 1);
}

#[test]
fn test_invalid_infile() {
    let path = filepath("missing.sql");
    let out = sqlformat(&[&path, "-r"]);
    assert!(stderr(&out).starts_with("[ERROR] Failed to read"), "stderr: {}", stderr(&out));
    assert_eq!(code(&out), 1);
}

#[test]
fn test_invalid_outfile() {
    let path = filepath("function.sql");
    // Changed: Python uses "/missing/function.sql"; use a directory that is
    // guaranteed not to exist so this is reliable on Windows too.
    let outpath = tmpdir().join("missing").join("function.sql");
    let out = sqlformat(&[&path, "-r", "-o", outpath.to_str().unwrap()]);
    assert!(stderr(&out).starts_with("[ERROR] Failed to open"), "stderr: {}", stderr(&out));
    assert_eq!(code(&out), 1);
}

#[test]
fn test_stdout() {
    let path = filepath("begintag.sql");
    let expected = load_file("begintag.sql");
    let out = sqlformat(&[&path]);
    assert_eq!(stdout(&out), expected);
}

#[test]
fn test_script() {
    // Changed: `python -m sqlparse.cli --help` -> the sqlformat binary.
    let status = Command::new(env!("CARGO_BIN_EXE_sqlformat"))
        .arg("--help")
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(0));
}

const ENCODING_CASES: [(&str, &str); 2] = [("encoding_utf8.sql", "utf-8"), ("encoding_gbk.sql", "gbk")];

#[test]
fn test_encoding_stdout() {
    for (fpath, encoding) in ENCODING_CASES {
        let path = filepath(fpath);
        let expected = load_file_enc(&path, encoding);
        let out = sqlformat(&[&path, "--encoding", encoding]);
        assert_eq!(code(&out), 0, "case {fpath}");
        // Changed: capfd decodes captured stdout; the binary writes UTF-8.
        assert_eq!(stdout(&out), expected, "case {fpath}");
    }
}

#[test]
fn test_encoding_output_file() {
    for (fpath, encoding) in ENCODING_CASES {
        let in_path = filepath(fpath);
        let expected = load_file_enc(&in_path, encoding);
        let out_path = tmpdir().join("encoding_out.sql");
        let out_path = out_path.to_str().unwrap();
        let out = sqlformat(&[&in_path, "--encoding", encoding, "-o", out_path]);
        assert_eq!(code(&out), 0, "case {fpath}");
        let got = load_file_enc(out_path, encoding);
        assert_eq!(got, expected, "case {fpath}");
    }
}

#[test]
fn test_encoding_stdin() {
    for (fpath, encoding) in ENCODING_CASES {
        let path = filepath(fpath);
        let expected = load_file_enc(&path, encoding);
        // Changed: Python swaps sys.stdin for the open file and the CLI reads
        // sys.stdin.buffer; here the raw file bytes are piped to stdin.
        let bytes = std::fs::read(&path).unwrap();
        let out = sqlformat_stdin(&["-", "--encoding", encoding], &bytes);
        assert_eq!(code(&out), 0, "case {fpath}");
        assert_eq!(stdout(&out), expected, "case {fpath}");
    }
}

#[test]
fn test_encoding() {
    let path = filepath("test_cp1251.sql");
    let expected = "insert into foo values (1); -- Песня про надежду\n";
    let out = sqlformat(&[&path, "--encoding=cp1251"]);
    assert_eq!(stdout(&out), expected);
}

/// Test CLI with multiple files and --in-place flag.
#[test]
fn test_cli_multiple_files_with_inplace() {
    let dir = tmpdir();
    let file1 = write(&dir.join("test1.sql"), "select   *   from   foo");
    let file2 = write(&dir.join("test2.sql"), "select   *   from   bar");

    let out = sqlformat(&[&file1, &file2, "--in-place", "--reindent"]);

    assert_eq!(code(&out), 0);
    // Files should be modified in-place
    assert!(read(&file1).contains("select"));
    assert!(read(&file2).contains("select"));
}

/// Test that multiple files require --in-place flag.
#[test]
fn test_cli_multiple_files_without_inplace_fails() {
    let dir = tmpdir();
    let file1 = write(&dir.join("test1.sql"), "select * from foo");
    let file2 = write(&dir.join("test2.sql"), "select * from bar");

    let out = sqlformat(&[&file1, &file2]);

    assert_ne!(code(&out), 0); // Should fail
    assert!(stderr(&out).contains("Multiple files require --in-place flag"));
}

/// Test that --in-place flag cannot be used with stdin.
#[test]
fn test_cli_inplace_with_stdin_fails() {
    let out = sqlformat(&["-", "--in-place"]);
    assert_ne!(code(&out), 0); // Should fail
    assert!(stderr(&out).contains("Cannot use --in-place with stdin"));
}

/// Test that -o cannot be used with multiple files.
#[test]
fn test_cli_outfile_with_multiple_files_fails() {
    let dir = tmpdir();
    let file1 = write(&dir.join("test1.sql"), "select * from foo");
    let file2 = write(&dir.join("test2.sql"), "select * from bar");
    let outp = dir.join("out.sql");

    let out = sqlformat(&[&file1, &file2, "-o", outp.to_str().unwrap()]);
    assert_ne!(code(&out), 0); // Should fail
    assert!(stderr(&out).contains("Cannot use -o/--outfile with multiple files"));
}

/// Test --in-place flag with a single file.
#[test]
fn test_cli_single_file_inplace() {
    let dir = tmpdir();
    let test_file = write(&dir.join("test.sql"), "select   *   from   foo");

    let out = sqlformat(&[&test_file, "--in-place", "--keywords", "upper"]);

    assert_eq!(code(&out), 0);
    assert!(read(&test_file).contains("SELECT"));
}

/// Test that errors in one file don't stop processing of others.
#[test]
fn test_cli_error_handling_continues() {
    let dir = tmpdir();
    let file1 = write(&dir.join("test1.sql"), "select * from foo");
    // file2 doesn't exist - it will cause an error
    let file3 = write(&dir.join("test3.sql"), "select * from baz");
    let missing = dir.join("nonexistent.sql");

    let out = sqlformat(&[&file1, missing.to_str().unwrap(), &file3, "--in-place"]);

    // Should return error code but still process valid files
    assert_ne!(code(&out), 0);
    assert!(read(&file1).contains("select * from foo"));
    assert!(read(&file3).contains("select * from baz"));
    assert!(stderr(&out).contains("Failed to read"));
}

/// A statement that exceeds MAX_GROUPING_TOKENS, so formatting with
/// --reindent raises SQLParseError.
fn too_many_tokens_sql() -> String {
    format!("select {}a from t", "a, ".repeat(6000))
}

#[test]
fn test_cli_inplace_keeps_file_on_format_error() {
    let dir = tmpdir();
    let sql = too_many_tokens_sql();
    let test_file = write(&dir.join("test.sql"), &sql);

    let out = sqlformat(&[&test_file, "--in-place", "--reindent"]);

    assert_eq!(code(&out), 1);
    assert_eq!(read(&test_file), sql);
    assert!(stderr(&out).starts_with("[ERROR] Failed to format"));
}

#[test]
fn test_cli_outfile_keeps_file_on_format_error() {
    let dir = tmpdir();
    let in_file = write(&dir.join("in.sql"), &too_many_tokens_sql());
    let out_file = write(&dir.join("out.sql"), "select 1");

    let out = sqlformat(&[&in_file, "-o", &out_file, "--reindent"]);

    assert_eq!(code(&out), 1);
    assert_eq!(read(&out_file), "select 1");
    assert!(stderr(&out).starts_with("[ERROR] Failed to format"));
}
