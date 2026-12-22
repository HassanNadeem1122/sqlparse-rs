//! Rust half of the differential test. Reads a JSON list of SQL strings and
//! writes, per input, the same record shape as `tools/diff/py_run.py`.
//!
//! cargo run --release --example diff_run -- tools/diff/corpus.json out.jsonl

use std::fs;
use std::io::{BufWriter, Write};

use serde_json::{json, Value};
use sqlparse_rs::{Case, FormatOptions, Kind, Node, OutputLanguage};

fn options_from_json(v: &Value) -> FormatOptions {
    let mut o = FormatOptions::default();
    let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let n = |k: &str| v.get(k).and_then(Value::as_u64).map(|x| x as usize);
    let s = |k: &str| v.get(k).and_then(Value::as_str);
    o.keyword_case = s("keyword_case").and_then(Case::parse);
    o.identifier_case = s("identifier_case").and_then(Case::parse);
    o.output_format = match s("output_format") {
        Some("python") => Some(OutputLanguage::Python),
        Some("php") => Some(OutputLanguage::Php),
        _ => None,
    };
    o.strip_comments = b("strip_comments");
    o.use_space_around_operators = b("use_space_around_operators");
    o.strip_whitespace = b("strip_whitespace");
    o.truncate_strings = n("truncate_strings");
    o.truncate_char = s("truncate_char").map(str::to_string);
    o.indent_columns = b("indent_columns");
    o.reindent = b("reindent");
    o.reindent_aligned = b("reindent_aligned");
    o.indent_after_first = b("indent_after_first");
    o.indent_tabs = b("indent_tabs");
    o.indent_width = n("indent_width");
    o.wrap_after = n("wrap_after").unwrap_or(0);
    o.comma_first = b("comma_first");
    o.compact = b("compact");
    o
}

fn ttype_name(t: sqlparse_rs::TokenType) -> String {
    let p = t.path();
    p.strip_prefix("Token.").map(str::to_string).unwrap_or(p)
}

fn err(e: sqlparse_rs::SqlParseError) -> Value {
    match e {
        sqlparse_rs::SqlParseError::NotImplemented(_) => json!("ERROR: not implemented"),
        e => json!(format!("ERROR: {e}")),
    }
}

fn walk_names(n: Node<'_>, out: &mut Vec<Value>) {
    for t in n.tokens() {
        if t.is_group() {
            if matches!(t.kind(), Kind::Identifier | Kind::Function) {
                out.push(json!([
                    t.kind().name(),
                    t.to_string(),
                    t.get_real_name(),
                    t.get_alias(),
                    t.get_name(),
                    t.get_parent_name()
                ]));
            }
            walk_names(t, out);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let corpus: Vec<String> = serde_json::from_str(&fs::read_to_string(&args[1]).expect("corpus")).expect("json");
    // SQLPARSE_DIFF_OPTIONS overrides the option list (py_run.py and compare.py read it too).
    let opts_path = std::env::var("SQLPARSE_DIFF_OPTIONS")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/tools/diff/options.json").to_string());
    let opts: Vec<Value> = serde_json::from_str(&fs::read_to_string(opts_path).expect("options")).expect("json");
    let opts: Vec<FormatOptions> = opts.iter().map(options_from_json).collect();
    let mut out = BufWriter::new(fs::File::create(&args[2]).expect("out"));
    for sql in &corpus {
        let tokens: Vec<Value> =
            sqlparse_rs::tokenize(sql).into_iter().map(|(t, v)| json!([ttype_name(t), v])).collect();
        let split = sqlparse_rs::split(sql);
        let (tree, names) = match sqlparse_rs::parse(sql) {
            Ok(stmts) => {
                let tree: Vec<String> =
                    stmts.iter().map(|s| format!("{}\n{}", s.get_type(), s.pprint_tree())).collect();
                let mut names = Vec::new();
                for s in &stmts {
                    walk_names(s.root(), &mut names);
                }
                (json!(tree), json!(names))
            }
            Err(e) => (err(e.clone()), err(e)),
        };
        let format: Vec<Value> = opts
            .iter()
            .map(|o| match sqlparse_rs::format(sql, o) {
                Ok(s) => json!(s),
                Err(e) => err(e),
            })
            .collect();
        let rec = json!({"tokens": tokens, "split": split, "tree": tree, "names": names, "format": format});
        writeln!(out, "{rec}").expect("write");
    }
    eprintln!("rust done: {}", corpus.len());
}
