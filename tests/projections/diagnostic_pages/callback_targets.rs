//! Calls through locals in a module review: aliases, branches, shadowing and
//! values that the review must report as dynamic.
use super::{check_input, Value};
use serde_json::json;

const HELPER: &str = r#"module helper;
@id("lib.score") fn score(x: i64) -> i64 { x }
@id("lib.rate") fn rate(x: i64) -> i64 { x + 1 }
"#;
const PROBE: &str = r#"module probe;
use function @id("lib.score") from helper as compute;
use function @id("lib.rate") from helper as rate;
// 🌿 same(0)
@id("probe.relay") fn relay(callback: fn(i64) -> i64, v: i64) -> i64 { callback(v) }
@id("probe.pick") fn pick(flag: bool) -> i64 {
    let first = compute;
    let second = rate;
    let same = if flag { first } else { let again = first; again };
    let mixed = if flag { same } else { second };
    let rate = same;
    same(1) + mixed(2) + rate(3) + relay(mixed, 4)
}
"#;

fn review(probes: &[String]) -> Vec<Value> {
    let input: String = probes
        .iter()
        .map(|probe| format!("{}\n", json!({"moduleReview":[HELPER, probe]})))
        .collect();
    let run = check_input(&["--session-json", "--editor-json"], input.as_bytes());
    assert!(run.status.success(), "{run:?}");
    String::from_utf8(run.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn check_batch_session_editor_review_follows_computed_callbacks() {
    let agreed = PROBE.replace("else { second }", "else { first }");
    let rows = review(&[PROBE.to_owned(), agreed.clone(), PROBE.to_owned()]);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], rows[2]);
    for (row, probe, targets, resolution) in [
        (
            &rows[0],
            PROBE,
            json!(["lib.rate", "lib.score"]),
            "possible",
        ),
        (&rows[1], agreed.as_str(), json!(["lib.score"]), "exact"),
    ] {
        assert_eq!(row["diagnostics"], json!([]), "{row}");
        let site = |needle: &str, caller: &str, targets: &Value, resolution: &str| {
            let start = probe.find(needle).unwrap();
            let name = needle.split('(').next().unwrap();
            json!({"doc":1,"caller":caller,"targets":targets,"resolution":resolution,
                "name":name,"start":start,"end":start + name.len()})
        };
        let score = json!(["lib.score"]);
        assert_eq!(
            row["projection"]["indirect"],
            json!([
                site("callback(v)", "probe.relay", &json!([]), "dynamic"),
                site("same(1)", "probe.pick", &score, "exact"),
                site("mixed(2)", "probe.pick", &targets, resolution),
                // The local shadows the import of `lib.rate`.
                site("rate(3)", "probe.pick", &score, "exact"),
            ])
        );
    }
}

/// Both branches point directly at the same import. The old review profile
/// refused this expression. The direct-only protocol still must refuse it.
pub(super) fn assert_agreed_imports(row: &Value) {
    assert_eq!(row["diagnostics"], json!([]));
    let projection = &row["projection"];
    let uses = projection["references"].as_array().unwrap();
    assert_eq!(uses.len(), 2);
    assert!(uses.iter().all(|site| site["target"] == "lib.score"));
    let calls = projection["indirect"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    for call in calls {
        assert_eq!(call["resolution"], "exact");
        assert_eq!(call["targets"], json!(["lib.score"]));
    }
}
