//! Port of upstream tests/test_cli.py.
//!
//! Changed throughout: Python calls `sqlparse.cli.main([...])` in-process;
//! here the built `sqlformat` binary is run. A `main()` return value or
//! `SystemExit` code maps to the process exit status (argparse usage
//! errors: 2, `[ERROR]` messages: 1, success: 0).

#![cfg(feature = "cli")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use sqlparse_rs::utils::py_strip;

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
    // Python: raises SystemExit (argparse: missing filename). Upstream's
    // test_parser_empty checks the same thing through create_parser(), which
    // has no separate Rust API, so the two collapse into this test.
    let out = sqlformat(&[]);
    assert_eq!(code(&out), 2);
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
        "usage: sqlformat [OPTIONS] FILE [FILE ...]\nsqlformat: error: the following arguments are required: filename\n"
    );
}

#[test]
fn test_main_help() {
    // Call with the --help option as a basic sanity check. Upstream's
    // test_script does the same through `python -m sqlparse.cli`; with a
    // single binary the two collapse into this test.
    let out = sqlformat(&["--help"]);
    assert_eq!(code(&out), 0);
    let help = String::from_utf8_lossy(&out.stdout);
    assert!(help.starts_with("usage: sqlformat [OPTIONS] FILE [FILE ...]"), "{help}");
    for flag in ["--reindent", "--keywords", "--in-place", "--strip-comments", "--encoding"] {
        assert!(help.contains(flag), "help lacks {flag}");
    }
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
    // Upstream only checks that "select" is still there, which the input
    // already satisfies. Check the reindented text Python writes.
    assert_eq!(read(&file1), "select *\nfrom foo");
    assert_eq!(read(&file2), "select *\nfrom bar");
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
    assert_eq!(read(&test_file), "SELECT   *   FROM   foo");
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

// ---------------------------------------------------------------------
// Not in upstream's test_cli.py: the same command lines run by Python.
//
// tests/files/cli_expected.json holds what `python -m sqlparse` (Python
// 3.12, sqlparse 0.6.1) does for each case: exit code, stdout, stderr and
// the files left behind. tools/gen_cli_cases.py writes it. Nothing below
// states from memory what argparse does.
// ---------------------------------------------------------------------

fn unhex(v: &serde_json::Value) -> Vec<u8> {
    let s = v.as_str().expect("hex string");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn fixture(name: &str) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(filepath(name)).unwrap()).unwrap()
}

/// Run the binary in `dir` with `input` on stdin.
fn sqlformat_in(dir: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sqlformat"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run sqlformat");
    // A run that ends in a usage error never reads stdin.
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

/// Run every case of one group and compare with what Python did.
fn check_python_cases(group: &str) {
    let fixture = fixture("cli_expected.json");
    let cases: Vec<_> = fixture["cases"].as_array().unwrap().iter().filter(|c| c["group"] == group).collect();
    assert!(!cases.is_empty(), "no cases in group {group}");
    for case in cases {
        let dir = tmpdir();
        for (name, content) in case["files"].as_object().unwrap() {
            std::fs::write(dir.join(name), unhex(content)).unwrap();
        }
        let args: Vec<&str> = case["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
        let input = if case["stdin"].is_null() { Vec::new() } else { unhex(&case["stdin"]) };
        let out = sqlformat_in(&dir, &args, &input);
        let (got_out, got_err) = (stdout(&out), stderr(&out));
        let what = format!("sqlformat {args:?}\nstdout: {got_out:?}\nstderr: {got_err:?}");

        assert_eq!(i64::from(code(&out)), case["code"].as_i64().unwrap(), "exit code of {what}");
        assert_eq!(got_out, case["stdout"].as_str().unwrap(), "stdout of {what}");
        match case.get("stderr") {
            Some(want) => assert_eq!(got_err, want.as_str().unwrap(), "stderr of {what}"),
            // The rest of the line is the operating system's message,
            // which Python and Rust word differently.
            None => assert!(got_err.starts_with(case["stderr_prefix"].as_str().unwrap()), "stderr of {what}"),
        }
        for (name, want) in case["after"].as_object().unwrap() {
            let path = dir.join(name);
            if want.is_null() {
                assert!(!path.exists(), "{name} exists after {what}");
            } else {
                let got = std::fs::read(&path).unwrap_or_else(|e| panic!("{name} after {what}: {e}"));
                assert_eq!(got, unhex(want), "{name} after {what}");
            }
        }
        // Whatever happened, no temporary file is left behind.
        for entry in std::fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name();
            assert!(!name.to_string_lossy().ends_with(".tmp"), "{name:?} left by {what}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `--comma_first -r a.sql` is a usage error, not `comma_first="-r"`.
#[test]
fn test_option_value_is_never_an_option() {
    check_python_cases("value_not_option");
}

/// `-o=out.sql` writes `out.sql`; `-k=upper` and `-rk=upper` work.
#[test]
fn test_attached_option_values() {
    check_python_cases("attached_value");
}

/// `-o ''` and `--outfile=` mean "no outfile".
#[test]
fn test_empty_outfile_is_no_outfile() {
    check_python_cases("empty_outfile");
}

/// A file named `-1` is a file name; so is anything with a space.
#[test]
fn test_negative_number_is_a_filename() {
    check_python_cases("negative_number");
}

/// `-r=1`: "ignored explicit argument '1'".
#[test]
fn test_flag_with_explicit_argument() {
    check_python_cases("explicit_argument");
}

/// Integer options take what Python's `int()` takes, of any size.
#[test]
fn test_int_option_syntax() {
    check_python_cases("int_syntax");
}

/// Usage errors: argparse's order, wording and exit code 2.
#[test]
fn test_usage_errors() {
    check_python_cases("usage_errors");
}

/// `--help` is `COLUMNS=80 sqlformat -h` of Python 3.12, byte for byte.
#[test]
fn test_help_matches_python() {
    check_python_cases("help");
}

/// `utf-16` and `utf-32` read the BOM and write one; the `-le` and `-be`
/// forms do neither.
#[test]
fn test_utf16_and_utf32() {
    check_python_cases("utf16");
}

/// `1252`, `latin5`, `iso8859`, `IBM437`: Python's names, Python's tables.
#[test]
fn test_codec_names() {
    check_python_cases("codec_names");
}

#[test]
fn test_plain_runs_match_python() {
    check_python_cases("plain");
}

// ---------------------------------------------------------------------
// Encodings. tests/files/codecs_expected.json is written by
// tools/gen_codecs.py from Python 3.12: every codec name Python resolves,
// and what Python decodes and encodes with each single-byte codec.
// ---------------------------------------------------------------------

/// Codecs implemented in the binary itself.
const NATIVE_CODECS: [&str; 10] = [
    "ascii",
    "iso8859-1",
    "utf-16",
    "utf-16-be",
    "utf-16-le",
    "utf-32",
    "utf-32-be",
    "utf-32-le",
    "utf-8",
    "utf-8-sig",
];

/// Codecs handed to `encoding_rs` (WHATWG tables).
const WHATWG_CODECS: [&str; 8] = ["big5", "euc_jp", "euc_kr", "gb18030", "gb2312", "gbk", "iso2022_jp", "shift_jis"];

/// Codecs Python has that the binary rejects as "unsupported encoding".
const UNSUPPORTED_CODECS: [&str; 40] = [
    "base64",
    "big5hkscs",
    "bz2",
    "charmap",
    "cp037",
    "cp1026",
    "cp1140",
    "cp273",
    "cp424",
    "cp500",
    "cp864",
    "cp875",
    "cp932",
    "cp949",
    "cp950",
    "euc_jis_2004",
    "euc_jisx0213",
    "hex",
    "hz",
    "idna",
    "iso2022_jp_1",
    "iso2022_jp_2",
    "iso2022_jp_2004",
    "iso2022_jp_3",
    "iso2022_jp_ext",
    "iso2022_kr",
    "johab",
    "mbcs",
    "oem",
    "punycode",
    "quopri",
    "raw-unicode-escape",
    "rot-13",
    "shift_jis_2004",
    "shift_jisx0213",
    "undefined",
    "unicode-escape",
    "utf-7",
    "uu",
    "zlib",
];

/// Run `job` for every item on a few threads: these tests start hundreds
/// of processes.
fn for_each_parallel<T: Sync>(items: &[T], job: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::SeqCst)) {
                    job(item);
                }
            });
        }
    });
}

/// `select '<bytes>'`: inside a string literal the formatter leaves every
/// character alone, whatever it is.
fn literal(bytes: &[u8]) -> Vec<u8> {
    [b"select '", bytes, b"'"].concat()
}

/// The chars of bytes 0x80..=0xFF of a single-byte codec, as recorded from
/// Python: `None` where Python raises.
fn decode_table(codec: &serde_json::Value) -> Vec<Option<String>> {
    let table: Vec<_> = codec["decode"].as_array().unwrap().iter().map(|c| c.as_str().map(String::from)).collect();
    assert_eq!(table.len(), 128);
    table
}

/// Every single-byte codec decodes, rejects and encodes each byte exactly
/// as Python does.
#[test]
fn test_single_byte_codecs_match_python() {
    let fixture = fixture("codecs_expected.json");
    let codecs: Vec<_> = fixture["single_byte"].as_object().unwrap().iter().collect();
    assert_eq!(codecs.len(), 61);
    let dir = tmpdir();

    for_each_parallel(&codecs, |&(name, codec)| {
        let table = decode_table(codec);
        let bytes: Vec<u8> = (0x80u8..=0xFF).zip(&table).filter(|(_, c)| c.is_some()).map(|(b, _)| b).collect();
        let text: String = table.iter().flatten().map(String::as_str).collect();
        let input = format!("{name}.sql");
        std::fs::write(dir.join(&input), literal(&bytes)).unwrap();

        // Decoding: stdout is UTF-8.
        let out = sqlformat_in(&dir, &[&input, "--encoding", name], b"");
        assert_eq!(code(&out), 0, "{name}: {}", stderr(&out));
        assert_eq!(stdout(&out), format!("select '{text}'"), "{name}");

        // Encoding: Python does not always write the bytes it read
        // (mac-arabic has two bytes for a space and writes 0xA0).
        let output = format!("{name}.out");
        let out = sqlformat_in(&dir, &[&input, "--encoding", name, "-o", &output], b"");
        assert_eq!(code(&out), 0, "{name}: {}", stderr(&out));
        assert_eq!(std::fs::read(dir.join(&output)).unwrap(), unhex(&codec["encoded"]), "{name}");

        // Each byte Python leaves undefined, in a file of its own; one run
        // reports them all. Python: UnicodeDecodeError, a traceback and
        // exit code 1.
        let undefined: Vec<u8> = (0x80u8..=0xFF).zip(&table).filter(|(_, c)| c.is_none()).map(|(b, _)| b).collect();
        if undefined.is_empty() {
            return;
        }
        let files: Vec<String> = undefined.iter().map(|byte| format!("{name}-{byte:02x}.sql")).collect();
        for (file, byte) in files.iter().zip(&undefined) {
            std::fs::write(dir.join(file), literal(&[*byte])).unwrap();
        }
        let mut args: Vec<&str> = files.iter().map(String::as_str).collect();
        args.extend(["--in-place", "--encoding", name]);
        let out = sqlformat_in(&dir, &args, b"");
        let want: String = files
            .iter()
            .zip(&undefined)
            .map(|(file, byte)| {
                format!("[ERROR] Failed to read {file}: '{name}' codec can't decode byte 0x{byte:02x} in position 8\n")
            })
            .collect();
        assert_eq!(code(&out), 1, "{name}");
        assert_eq!(stderr(&out), want, "{name}");
        for (file, byte) in files.iter().zip(&undefined) {
            assert_eq!(std::fs::read(dir.join(file)).unwrap(), literal(&[*byte]), "{file}");
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a run with `--encoding=<name>` must do when Python resolves `name`
/// to `codec` (`None`: Python does not know the name).
fn check_codec_name(dir: &Path, fixture: &serde_json::Value, name: &str, codec: Option<&str>) {
    let run = |file: &str| sqlformat_in(dir, &[file, &format!("--encoding={name}")], b"");
    let Some(codec) = codec else {
        // Python: LookupError, a traceback and exit code 1.
        let out = run("ascii.sql");
        assert_eq!(code(&out), 1, "{name:?}");
        assert_eq!(stderr(&out), format!("[ERROR] Failed to read ascii.sql: unknown encoding: {name}\n"));
        return;
    };
    if let Some(table) = fixture["single_byte"].get(codec) {
        // The right table, not just some table.
        let out = run(&format!("{codec}.sql"));
        let text: String = decode_table(table).iter().flatten().map(String::as_str).collect();
        assert_eq!(code(&out), 0, "{name:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), format!("select '{text}'"), "{name:?}");
    } else if NATIVE_CODECS.contains(&codec) || WHATWG_CODECS.contains(&codec) {
        let file = match codec {
            "utf-16" | "utf-16-le" | "utf-16-be" | "utf-32" | "utf-32-le" | "utf-32-be" => format!("{codec}.sql"),
            _ => "ascii.sql".to_string(),
        };
        let out = run(&file);
        assert_eq!(code(&out), 0, "{name:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "select 1", "{name:?}");
    } else {
        assert!(UNSUPPORTED_CODECS.contains(&codec), "{codec} is in no list");
        let out = run("ascii.sql");
        assert_eq!(code(&out), 1, "{name:?}");
        assert_eq!(stderr(&out), format!("[ERROR] Failed to read ascii.sql: unsupported encoding: {name}\n"));
    }
}

/// A directory with one input file per codec for [`check_codec_name`].
fn codec_name_dir(fixture: &serde_json::Value) -> PathBuf {
    let dir = tmpdir();
    let units: Vec<u16> = "select 1".encode_utf16().collect();
    let utf16 = |be: bool| units.iter().flat_map(|u| if be { u.to_be_bytes() } else { u.to_le_bytes() }).collect();
    let utf32 = |be: bool| {
        units.iter().flat_map(|&u| if be { u32::from(u).to_be_bytes() } else { u32::from(u).to_le_bytes() }).collect()
    };
    let files: [(&str, Vec<u8>); 7] = [
        ("ascii.sql", b"select 1".to_vec()),
        ("utf-16.sql", [vec![0xFF, 0xFE], utf16(false)].concat()),
        ("utf-16-le.sql", utf16(false)),
        ("utf-16-be.sql", utf16(true)),
        ("utf-32.sql", [vec![0xFF, 0xFE, 0, 0], utf32(false)].concat()),
        ("utf-32-le.sql", utf32(false)),
        ("utf-32-be.sql", utf32(true)),
    ];
    for (name, content) in files {
        std::fs::write(dir.join(name), content).unwrap();
    }
    for (name, codec) in fixture["single_byte"].as_object().unwrap() {
        let bytes: Vec<u8> =
            (0x80u8..=0xFF).zip(decode_table(codec)).filter(|(_, c)| c.is_some()).map(|(b, _)| b).collect();
        std::fs::write(dir.join(format!("{name}.sql")), literal(&bytes)).unwrap();
    }
    dir
}

/// Every name and alias Python knows resolves to the codec Python picks,
/// or is rejected as unsupported; the three lists above are complete.
#[test]
fn test_every_python_codec_name() {
    let fixture = fixture("codecs_expected.json");
    let names: Vec<(&String, &str)> =
        fixture["names"].as_object().unwrap().iter().map(|(name, codec)| (name, codec.as_str().unwrap())).collect();
    assert_eq!(names.len(), 444);

    let mut codecs: Vec<&str> = names.iter().map(|(_, codec)| *codec).collect();
    codecs.sort_unstable();
    codecs.dedup();
    let mut listed: Vec<&str> = fixture["single_byte"].as_object().unwrap().keys().map(String::as_str).collect();
    listed.extend(NATIVE_CODECS);
    listed.extend(WHATWG_CODECS);
    listed.extend(UNSUPPORTED_CODECS);
    listed.sort_unstable();
    assert_eq!(codecs, listed, "each codec Python has is in exactly one list");

    let dir = codec_name_dir(&fixture);
    for_each_parallel(&names, |(name, codec)| check_codec_name(&dir, &fixture, name, Some(codec)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Case, `-`, `_`, spaces and dots in a codec name count as in Python:
/// `UTF 16 LE` is a codec, `utf.8`, `utf8-sig` and `cp-1252` are not.
#[test]
fn test_codec_name_spellings() {
    let fixture = fixture("codecs_expected.json");
    let spellings: Vec<(&String, Option<&str>)> =
        fixture["spellings"].as_object().unwrap().iter().map(|(name, codec)| (name, codec.as_str())).collect();
    assert!(spellings.iter().any(|(name, codec)| *name == "utf.8" && codec.is_none()));
    assert!(spellings.iter().any(|(name, codec)| *name == "UTF 16 LE" && *codec == Some("utf-16-le")));
    let dir = codec_name_dir(&fixture);
    for_each_parallel(&spellings, |(name, codec)| check_codec_name(&dir, &fixture, name, *codec));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Input that Python's codecs reject. Python ends with a traceback and
/// exit code 1; the binary reports the error and exits with 1 too.
#[test]
fn test_undecodable_input() {
    let dir = tmpdir();
    let cases: [(&str, &[u8], &str); 12] = [
        // Text files need the BOM (`bytes.decode("utf-16")` does not).
        ("utf-16", b"s\0e\0", "UTF-16 stream does not start with BOM"),
        ("utf-32", b"s\0\0\0", "UTF-32 stream does not start with BOM"),
        ("utf-16", b"\xff\xfes", "'utf-16' codec can't decode the input"),
        ("utf-16", b"s", "'utf-16' codec can't decode the input"),
        ("utf-16", b"\xff\xfe\x00\xd8", "'utf-16' codec can't decode the input"),
        ("utf-16-le", b"\x00\xdc\x00\xd8", "'utf-16-le' codec can't decode the input"),
        ("utf-16-be", b"\x00s\x00", "'utf-16-be' codec can't decode the input"),
        ("utf-32", b"\xff\xfe\x00", "'utf-32' codec can't decode the input"),
        ("utf-32-le", b"\x00\xd8\x00\x00", "'utf-32-le' codec can't decode the input"),
        ("utf-32-le", b"\x00\x00\x11\x00", "'utf-32-le' codec can't decode the input"),
        ("utf-8", b"select \xe9", "'utf-8' codec can't decode the input"),
        ("ascii", b"select \xe9", "'ascii' codec can't decode byte 0xe9 in position 7"),
    ];
    for (encoding, bytes, message) in cases {
        std::fs::write(dir.join("in.sql"), bytes).unwrap();
        let out = sqlformat_in(&dir, &["in.sql", "--encoding", encoding], b"");
        assert_eq!(code(&out), 1, "{encoding} {bytes:?}");
        assert!(out.stdout.is_empty(), "{encoding} {bytes:?}");
        assert_eq!(stderr(&out), format!("[ERROR] Failed to read in.sql: {message}\n"), "{encoding} {bytes:?}");
    }
}

/// A character the output codec cannot write: `-i upper` turns the micro
/// sign into a Greek capital mu, which cp1252 and latin-1 lack. Python
/// truncates the file and ends with a traceback; here the file is kept.
#[test]
fn test_unencodable_output_keeps_file() {
    let dir = tmpdir();
    for encoding in ["cp1252", "latin-1"] {
        std::fs::write(dir.join("in.sql"), b"select \xb5").unwrap();
        std::fs::write(dir.join("out.sql"), b"keep me").unwrap();
        let args = ["in.sql", "--encoding", encoding, "-i", "upper"];
        let out = sqlformat_in(&dir, &args, b"");
        assert_eq!((code(&out), stdout(&out).as_str()), (0, "select \u{39c}"), "{encoding}");

        let out = sqlformat_in(&dir, &[&args[..], &["-o", "out.sql"]].concat(), b"");
        assert_eq!(code(&out), 1, "{encoding}");
        assert_eq!(
            stderr(&out),
            format!("[ERROR] Failed to write out.sql: '{encoding}' codec can't encode the output\n")
        );
        assert_eq!(std::fs::read(dir.join("out.sql")).unwrap(), b"keep me", "{encoding}");

        let out = sqlformat_in(&dir, &[&args[..], &["--in-place"]].concat(), b"");
        assert_eq!(code(&out), 1, "{encoding}");
        assert_eq!(std::fs::read(dir.join("in.sql")).unwrap(), b"select \xb5", "{encoding}");
    }
}

// ---------------------------------------------------------------------
// Robustness.
// ---------------------------------------------------------------------

/// A file name that is not valid Unicode: a byte that is not UTF-8.
#[cfg(unix)]
fn non_unicode_name() -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(b"caf\xe9.sql".to_vec())
}

/// A file name that is not valid Unicode: an unpaired surrogate.
#[cfg(windows)]
fn non_unicode_name() -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt;
    let units: Vec<u16> = "caf".encode_utf16().chain([0xD800]).chain(".sql".encode_utf16()).collect();
    std::ffi::OsString::from_wide(&units)
}

/// A file whose name is not valid Unicode is read and written like any
/// other, as in Python.
#[cfg(any(unix, windows))]
#[test]
fn test_non_unicode_filename() {
    let dir = tmpdir();
    let name = non_unicode_name();
    assert!(name.to_str().is_none());
    if std::fs::write(dir.join(&name), "select 1").is_err() {
        return; // This file system (macOS) only takes Unicode names.
    }
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(env!("CARGO_BIN_EXE_sqlformat"))
            .args(args)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let out = run(&[name.as_ref(), "-k".as_ref(), "upper".as_ref()]);
    assert_eq!((code(&out), stdout(&out).as_str(), stderr(&out).as_str()), (0, "SELECT 1", ""));

    let out = run(&[name.as_ref(), "--in-place".as_ref(), "-k".as_ref(), "upper".as_ref()]);
    assert_eq!((code(&out), stdout(&out).as_str(), stderr(&out).as_str()), (0, "", ""));
    assert_eq!(std::fs::read(dir.join(&name)).unwrap(), b"SELECT 1");

    // Changed: Python takes such a string as an option value too. A Rust
    // string cannot hold it, so here it is a usage error.
    for option in ["--encoding", "-o", "-k", "--comma_first"] {
        let out = run(&["a.sql".as_ref(), option.as_ref(), name.as_ref()]);
        assert_eq!(code(&out), 2, "{option}");
        let err = stderr(&out);
        assert!(err.starts_with("usage: sqlformat [OPTIONS] FILE [FILE ...]\nsqlformat: error: argument "), "{err}");
        assert!(err.contains(": value is not valid Unicode: 'caf"), "{err}");
    }
    // An unknown option is reported as one, lossily.
    let mut bogus = std::ffi::OsString::from("--");
    bogus.push(&name);
    let out = run(&["a.sql".as_ref(), bogus.as_ref()]);
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("sqlformat: error: unrecognized arguments: --caf"), "{}", stderr(&out));
}

/// Output of every kind to a pipe nobody reads: the exit code is the
/// usual one, never that of a panic (101).
#[test]
fn test_closed_pipe_never_panics() {
    let dir = tmpdir();
    std::fs::write(dir.join("c.sql"), "select a,b,c from t where x=1 and y=2").unwrap();
    let cases: [(&[&str], i32); 6] = [
        (&["--help"], 0),
        (&["--version"], 0),
        (&["c.sql", "-r"], 0),
        (&["--bogus"], 2),
        (&["missing.sql"], 1),
        (&["c.sql", "-r", "--indent_width", "0"], 1),
    ];
    for (args, want) in cases {
        let closed = || {
            let (reader, writer) = std::io::pipe().unwrap();
            drop(reader);
            writer
        };
        let status = Command::new(env!("CARGO_BIN_EXE_sqlformat"))
            .args(args)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(closed())
            .stderr(closed())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(want), "sqlformat {args:?}");
    }
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// `-o` and `--in-place` write a temporary file and rename it over the
/// target: nothing else is left in the directory, and a target that
/// cannot be replaced keeps its content.
#[test]
fn test_output_file_is_replaced_whole() {
    let dir = tmpdir();
    std::fs::write(dir.join("in.sql"), "select 1").unwrap();

    let out = sqlformat_in(&dir, &["in.sql", "-k", "upper", "-o", "new.sql"], b"");
    assert_eq!((code(&out), stderr(&out).as_str()), (0, ""));
    let out = sqlformat_in(&dir, &["in.sql", "-k", "upper", "-o", "new.sql"], b"");
    assert_eq!((code(&out), stderr(&out).as_str()), (0, ""));
    assert_eq!(read(dir.join("new.sql").to_str().unwrap()), "SELECT 1");
    assert_eq!(file_names(&dir), ["in.sql", "new.sql"]);

    // A directory. Python: "[ERROR] Failed to open sub: [Errno 13] ...".
    std::fs::create_dir(dir.join("sub")).unwrap();
    let out = sqlformat_in(&dir, &["in.sql", "-o", "sub"], b"");
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).starts_with("[ERROR] Failed to open sub: "), "{}", stderr(&out));

    // A read-only file. Python: "[ERROR] Failed to open ro.sql: [Errno 13]
    // Permission denied: 'ro.sql'". A rename alone would replace it.
    let ro = dir.join("ro.sql");
    std::fs::write(&ro, "keep me").unwrap();
    let mut perms = std::fs::metadata(&ro).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&ro, perms.clone()).unwrap();
    // Root writes to read-only files; nothing to check then.
    if std::fs::OpenOptions::new().write(true).open(&ro).is_err() {
        for args in [&["in.sql", "-k", "upper", "-o", "ro.sql"][..], &["ro.sql", "-k", "upper", "--in-place"]] {
            let out = sqlformat_in(&dir, args, b"");
            assert_eq!(code(&out), 1, "{args:?}");
            assert!(stderr(&out).starts_with("[ERROR] Failed to open ro.sql: "), "{}", stderr(&out));
            assert_eq!(read(ro.to_str().unwrap()), "keep me");
        }
    }
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&ro, perms).unwrap();
    assert_eq!(file_names(&dir), ["in.sql", "new.sql", "ro.sql", "sub"]);
}

/// The file keeps its permissions, and a symlink stays a symlink.
#[cfg(unix)]
#[test]
fn test_inplace_keeps_mode_and_symlink() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmpdir();
    let file = dir.join("real.sql");
    std::fs::write(&file, "select 1").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink("real.sql", dir.join("link.sql")).unwrap();

    let out = sqlformat_in(&dir, &["link.sql", "-k", "upper", "--in-place"], b"");
    assert_eq!((code(&out), stderr(&out).as_str()), (0, ""));
    assert!(std::fs::symlink_metadata(dir.join("link.sql")).unwrap().is_symlink());
    assert_eq!(read(file.to_str().unwrap()), "SELECT 1");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777, 0o640);
    assert_eq!(file_names(&dir), ["link.sql", "real.sql"]);

    // A second hard link sees the new content: such a file is written in
    // place, as Python writes it.
    std::fs::hard_link(&file, dir.join("hard.sql")).unwrap();
    let out = sqlformat_in(&dir, &["real.sql", "-k", "lower", "--in-place"], b"");
    assert_eq!((code(&out), stderr(&out).as_str()), (0, ""));
    assert_eq!(read(dir.join("hard.sql").to_str().unwrap()), "select 1");
}

/// The rename fails while another program holds the file open without
/// allowing its deletion. The file keeps its content and the temporary
/// file is removed.
#[cfg(windows)]
#[test]
fn test_failed_rename_keeps_file() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
    let dir = tmpdir();
    std::fs::write(dir.join("in.sql"), "select 1").unwrap();
    std::fs::write(dir.join("held.sql"), "keep me").unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ_WRITE).open(dir.join("held.sql"));

    let out = sqlformat_in(&dir, &["in.sql", "-k", "upper", "-o", "held.sql"], b"");
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).starts_with("[ERROR] Failed to open held.sql: "), "{}", stderr(&out));
    drop(held);
    assert_eq!(read(dir.join("held.sql").to_str().unwrap()), "keep me");
    assert_eq!(file_names(&dir), ["held.sql", "in.sql"]);
}

/// A huge `--indent_width` is refused when reindenting. Python runs out of
/// memory there (MemoryError or OverflowError, a traceback, exit code 1).
#[test]
fn test_huge_indent_width() {
    let dir = tmpdir();
    std::fs::write(dir.join("c.sql"), "select a,b,c from t where x=1 and y=2").unwrap();
    let forty_nines = "9".repeat(40);
    for width in ["10001", "99999999999999", "9223372036854775807", "9223372036854775808", &forty_nines] {
        for flag in ["-r", "--indent_columns"] {
            let out = sqlformat_in(&dir, &["c.sql", flag, "--indent_width", width], b"");
            assert_eq!(code(&out), 1, "{flag} {width}");
            assert!(out.stdout.is_empty());
            assert_eq!(
                stderr(&out),
                "[ERROR] Invalid options: indent_width is too large (the maximum is 10000)\n",
                "{flag} {width}"
            );
        }
    }
    // The other checks come first, as in Python.
    let out = sqlformat_in(&dir, &["c.sql", "-r", "--indent_width", &forty_nines, "--wrap_after", "-1"], b"");
    assert_eq!(stderr(&out), "[ERROR] Invalid options: wrap_after requires a positive integer\n");
    // A huge wrap_after is fine, as in Python: see `test_int_option_syntax`.
}

/// Changed: `--version` prints the version of this crate, not of the
/// Python package it ports (0.6.1).
#[test]
fn test_version_is_the_crate_version() {
    let out = sqlformat(&["--version"]);
    assert_eq!((code(&out), stderr(&out).as_str()), (0, ""));
    assert_eq!(stdout(&out), format!("{}\n", env!("CARGO_PKG_VERSION")));
}
