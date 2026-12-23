use super::*;
use semaprax::audit_capsule::sha256_digest;
use serde_json::{json, Value};

const SOURCE: &str = r#"module lint;

// 🐝
@id("examples.bare")
fn bare() -> i64 { 2 }

@id("examples.only")
fn only(x: i64) -> i64
    requires x >= 0
{ x }

@id("examples.empty")
fn empty() -> i64
    requires true
    ensures true
    ensures true
{ 2 }

@id("app.main")
fn main() -> i64 {
    let _mark = 9;
    let unused = 0;
    42;
    _mark
}
"#;

fn review(root: &Path, source: &str) -> (Value, Output) {
    fs::write(root.join("input.spx"), source).unwrap();
    let run = || cli(root, &["input.spx", "--lint", "--review", "--json"]);
    let out = run();
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty());
    assert_eq!(out.stdout.last(), Some(&b'\n'));
    same_result(&out, &run());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.lint-review.v1");
    assert_eq!(doc["source"], sha256_digest(source.as_bytes()));
    assert_eq!(doc["authority"], "none");
    assert_eq!(doc["total"], doc["findings"].as_array().unwrap().len());
    (doc, out)
}

#[test]
fn lint_review_keeps_repeated_contracts_and_original_rules() {
    let root = fixture();
    let (doc, out) = review(&root, SOURCE);
    assert_eq!(doc["total"], 8, "{doc}");
    assert_eq!(
        doc["counts"],
        json!({"SPX-LINT001":1,"SPX-LINT002":1,"SPX-LINT003":1,"SPX-LINT007":1,"SPX-LINT008":1,"SPX-LINT009":3})
    );
    assert_eq!(doc["complete"], true);
    let mut last = 0;
    let mut slices = vec![];
    for row in doc["findings"].as_array().unwrap() {
        let start = row["start"].as_u64().unwrap() as usize;
        let end = row["end"].as_u64().unwrap() as usize;
        assert!(start >= last && start < end);
        slices.push(&SOURCE[start..end]);
        last = end;
    }
    assert_eq!(
        slices,
        ["bare", "only", "true", "true", "true", "unused", "42", "_mark"]
    );
    let brief = cli(
        &root,
        &["input.spx", "--lint", "--review", "--brief", "--json"],
    );
    let short: Value = serde_json::from_slice(&brief.stdout).unwrap();
    assert_eq!(short["evidence"], sha256_digest(&out.stdout));
    assert_eq!(short["counts"], doc["counts"]);
    assert_eq!(short["source"], doc["source"]);
    assert!(brief.stdout.len() < out.stdout.len());
    let summary = cli(&root, &["input.spx", "--lint", "--review", "--summary"]);
    assert_eq!(
        String::from_utf8(summary.stdout).unwrap(),
        format!(
            "8 lint {} compiler 0 incomplete\n",
            doc["compiler_warnings"]
        )
    );
    let lines = cli(&root, &["input.spx", "--lint", "--review", "--lines"]);
    let text = String::from_utf8(lines.stdout).unwrap();
    let mut output = text.lines();
    assert_eq!(
        output.next().unwrap(),
        format!("8 lint {} compiler 0 incomplete", doc["compiler_warnings"])
    );
    for f in doc["findings"].as_array().unwrap() {
        let line = output.next().unwrap();
        assert!(
            line.starts_with(&format!("{}@{} ", f["line"], f["start"])),
            "{line}"
        );
    }
    assert!(output.next().is_none());
    assert!(
        text.contains("discarded value\n")
            && text.contains("unused local unused\n")
            && text.contains("underscore read _mark\n")
    );
    let (drifted, _) = review(&root, &format!("// moved\n{SOURCE}"));
    assert_ne!(drifted["source"], doc["source"]);
    assert_eq!(drifted["counts"], doc["counts"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_review_marks_incomplete_and_never_promotes_invalid_input() {
    let root = fixture();
    let (doc, _) = review(
        &root,
        "module lint; fn helper() -> i64 { 0 } fn main() -> i64 { helper() }\n",
    );
    assert_eq!(doc["complete"], false);
    let functions = doc["functions"].as_array().unwrap();
    let persistent = |id: &str| {
        let found = functions.iter().find(|function| function["id"] == id);
        found.unwrap()["persistent"].clone()
    };
    assert_eq!(persistent("auto:lint.helper"), false);
    assert_eq!(persistent("lint.main"), true);
    let (doc, _) = review(
        &root,
        r#"module lint;
@id("app.main") fn main() -> i64 {
    let offset = 2;
    let callback = fn(value:i64)->i64 { value + offset };
    callback(40)
}"#,
    );
    assert_eq!(doc["complete"], false);
    assert!(doc["functions"][0]["skipped"].is_string());
    let text = cli(&root, &["input.spx", "--lint", "--review", "--summary"]);
    assert!(String::from_utf8_lossy(&text.stdout).ends_with("1 incomplete\n"));
    for flags in [
        vec!["--review"],
        vec!["--review", "--summary", "--json"],
        vec!["--review", "--lines", "--json"],
        vec!["--review", "--brief"],
        vec!["--review", "--json", "--brief"],
        vec!["--fatal-warnings", "--review", "--json"],
        vec!["--review", "--fix-plan", "--json"],
        vec!["--review", "--review", "--json"],
    ] {
        let out = cli(&root, &[&["input.spx", "--lint"][..], &flags].concat());
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
    for source in [INVALID, "module lint; fn main() -> i64 { missing }"] {
        fs::write(root.join("input.spx"), source).unwrap();
        let out = cli(&root, &["input.spx", "--lint", "--review", "--json"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("semaprax.lint-review"));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_review_refuses_to_truncate_inventory() {
    let root = fixture();
    let extra = "    1;\n".repeat(257);
    let source = format!("module lint;\n@id(\"app.main\") fn main() -> i64 {{\n{extra}    0\n}}\n");
    fs::write(root.join("input.spx"), &source).unwrap();
    for flags in [
        vec!["--json"],
        vec!["--brief", "--json"],
        vec!["--summary"],
        vec!["--lines"],
    ] {
        let out = cli(
            &root,
            &[&["input.spx", "--lint", "--review"][..], &flags].concat(),
        );
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(
            out.stdout.is_empty() && String::from_utf8_lossy(&out.stderr).contains("finding_limit")
        );
    }
    fs::remove_dir_all(root).unwrap();
}
