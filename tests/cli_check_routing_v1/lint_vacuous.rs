//! SPX-LINT012: contract clauses that hold for every value.
use super::*;

#[test]
fn lint_reports_only_clauses_no_value_can_falsify() {
    let root = fixture();
    let vacuous = [
        "result > 0 || true",
        "true || result > 0",
        "result == result",
        "x <= x",
        "x > 0 || x <= 0",
        "x == 0 || !(x == 0)",
        "!false && 1 < 2",
    ];
    // Each of these can be false or can fail, or says so only for one value.
    let silent = [
        "result > 0",
        "result > 0 && true",
        "result + 1 > result",
        "x == x + 0",
        "x > 0 || x < 0",
        "result > 0 || x > 0",
        "1 / x == 0 || true",
    ];
    let clauses: String = vacuous
        .iter()
        .chain(&silent)
        .map(|clause| format!("    ensures {clause}\n"))
        .collect();
    let source = format!(
        "module app.vacuous;\n@id(\"v.f\")\nfn f(x: i64) -> i64\n    requires x >= x\n{clauses}{{ x }}\n@id(\"v.g\")\nfn g(n: usize, y: f64) -> usize\n    requires y == y\n    ensures result >= 0usize\n{{ n }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    );
    let mut rows = lint_rows(&root, &source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{summary}");
    let lines: Vec<u64> = rows
        .iter()
        .filter(|row| row["code"] == "SPX-LINT012")
        .map(|row| row["location"]["line"].as_u64().unwrap())
        .collect();
    // `requires x >= x` is line 4, the vacuous clauses follow, and only the
    // unsigned bound of `g` is reported besides them.
    let mut expected: Vec<u64> = (4..5 + vacuous.len() as u64).collect();
    expected.push(
        source
            .lines()
            .position(|line| line.contains("result >= 0usize"))
            .unwrap() as u64
            + 1,
    );
    assert_eq!(lines, expected, "{source}\n{rows:?}");

    fs::write(root.join("input.spx"), &source).unwrap();
    let review = cli(&root, &["input.spx", "--lint", "--review", "--json"]);
    assert!(review.status.success(), "{review:?}");
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["counts"]["SPX-LINT012"], expected.len());
    assert!(review["counts"]["SPX-LINT009"].is_null());
}
