use super::*;

#[test]
fn review_distinguishes_unused_contract_only_and_reassigned_inputs() {
    let root = fixture();
    let source = r#"module usage;
@id("usage.sample")
fn sample(dead: i64, contract: i64, used: i64, _ignored: i64) -> i64
    requires contract >= 0
{
    let mut never = 1;
    let mut changes = 2;
    if used > 0 { changes = 3; 0 } else { 0 };
    never + changes + used
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    fs::write(root.join("usage.spx"), source).unwrap();
    let output = cli(&root, &["usage.spx", "--lint", "--review", "--json"]);
    assert!(output.status.success(), "{:?}", output);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let findings = report["findings"].as_array().unwrap();
    for (code, subject) in [
        ("SPX-LINT004", "dead"),
        ("SPX-LINT005", "contract"),
        ("SPX-LINT006", "never"),
    ] {
        assert!(
            findings
                .iter()
                .any(|row| row["code"] == code && row["subject"] == subject),
            "{report}"
        );
    }
    assert!(!findings.iter().any(|row| row["subject"] == "changes"
        || row["subject"] == "used"
        || row["subject"] == "_ignored"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_usage_pairs_sibling_assignments_and_loop_by_identity() {
    let root = fixture();
    let source = r#"module usage;
@id("usage.sample")
fn sample(x: i64, doc: i64) -> i64
    ensures result >= doc
{
    let mut counter = 0;
    while counter < x { counter = counter + 1; 0 }
    if x > 0 {
        let mut item = 2;
        item = 3;
        item
    } else {
        let mut item = 4;
        item
    }
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    fs::write(root.join("usage.spx"), source).unwrap();
    let out = cli(&root, &["usage.spx", "--lint", "--review", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["complete"], true, "{doc}");
    assert_eq!(doc["total"], 2, "{doc}");
    assert_eq!(doc["findings"][0]["subject"], "doc");
    assert_eq!(doc["findings"][0]["code"], "SPX-LINT005");
    assert_eq!(doc["findings"][1]["subject"], "item");
    assert_eq!(
        doc["findings"][1]["start"],
        source.find("item = 4").unwrap()
    );
    assert_eq!(doc["findings"][1]["code"], "SPX-LINT006");
    fs::remove_dir_all(root).unwrap();
}
