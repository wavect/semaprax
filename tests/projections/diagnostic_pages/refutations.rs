use super::{cli, cursor, expanded_diagnostic_rows, json, TempDir, Value};
use serde_json::json;
use sha2::{Digest, Sha256};

// The call violates the precondition, and next(0) violates the postcondition.
const SOURCE: &str = r#"module p.s114;
@id("next") fn next(n: i64) -> i64 requires n >= 0 && n <= 10 ensures result > 100 { n + 1 }
@id("y") fn y() -> i64 { next(0 - 1) }
@id("app.main") fn main() -> i64 { 0 }
"#;

fn binding(schema: &str, path: &str, code: &str, revision: &str, warnings: &str) -> String {
    let mut hash = Sha256::new();
    for field in [schema, path, SOURCE, code, revision] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    hash.update(warnings.as_bytes());
    format!("{:x}", semaprax::digest_hex::LowerHex(hash.finalize()))
}

#[test]
fn refuted_clauses_match_plain_check_in_pages_runs_and_detail() {
    let root = TempDir::new("refuted-pages");
    let file = root.join("lint.spx");
    let path = file.to_str().unwrap();
    std::fs::write(&file, SOURCE).unwrap();
    let ordinary = cli(&["check", path, "--json"], 0);
    assert!(ordinary.stderr.is_empty());
    let detail = cli(&["check", path, "--type-detail", "--json"], 0);
    assert!(detail.stderr.is_empty());
    assert_eq!(detail.stdout, ordinary.stdout);
    let stream = std::str::from_utf8(&ordinary.stdout).unwrap();
    let footer = stream.lines().last().unwrap();
    let warnings = stream
        .strip_suffix('\n')
        .unwrap()
        .strip_suffix(footer)
        .unwrap();
    let verified: Value = serde_json::from_str(footer).unwrap();
    assert_eq!(verified["status"], "verified");
    let revision = verified["revision"].as_str().unwrap();
    let expected: Vec<_> = warnings
        .lines()
        .enumerate()
        .map(|(ordinal, line)| {
            let row: Value = serde_json::from_str(line).unwrap();
            assert_eq!(row["code"], "SPX-S114");
            assert_eq!(row["severity"], "warning");
            let loc = &row["location"];
            json!([
                ordinal,
                row["code"],
                row["severity"],
                row["message"],
                row["path"],
                [loc["line"], loc["column"], loc["start"], loc["end"]],
                row["help"]
            ])
        })
        .collect();
    assert_eq!(expected.len(), 2);
    assert!(expected[1][3].as_str().unwrap().contains("next(0)"));

    for (mode, schema) in [
        ("1", "semaprax.check-page.v1"),
        ("runs", "semaprax.check-runs.v1"),
    ] {
        let fetch = |code: &str, after: Option<&str>| {
            let mut args = vec!["check", path, "--diagnostics", mode, "--code", code];
            if let Some(token) = after {
                args.extend(["--after", token]);
            }
            let page = json(&args, 0);
            assert_eq!(page["schema"], schema);
            assert_eq!(page["revision"], revision);
            assert_eq!(page["counts"], json!({"SPX-S114":2}));
            assert_eq!(page["total"], 2);
            assert_eq!(
                page["report"],
                binding(schema, path, code, revision, warnings)
            );
            page
        };
        let empty = fetch("SPX-T203", None);
        assert_eq!(empty["matched"], 0);
        assert_eq!(empty["rows"], json!([]));
        assert!(empty["next"].is_null());
        let first = fetch("SPX-S114", None);
        assert_eq!(first["matched"], 2);
        assert_eq!(first["offset"], 0);
        let mut rows = expanded_diagnostic_rows(&first);
        if mode == "1" {
            assert_eq!(first["next"], 1);
            let second = fetch("SPX-S114", Some(&cursor(&first)));
            assert_eq!(second["matched"], 2);
            assert_eq!(second["offset"], 1);
            assert!(second["next"].is_null());
            rows.extend(expanded_diagnostic_rows(&second));
        } else {
            assert!(first["next"].is_null());
        }
        assert_eq!(rows, expected);
    }
}

#[test]
fn refuted_clauses_are_not_sampled_on_a_rejected_file() {
    let root = TempDir::new("refuted-rejected");
    let file = root.join("lint.spx");
    let path = file.to_str().unwrap();
    std::fs::write(&file, SOURCE.replace("{ 0 }", "{ missing() }")).unwrap();
    for mode in ["1", "runs"] {
        let page = json(
            &["check", path, "--diagnostics", mode, "--code", "SPX-S114"],
            1,
        );
        assert!(page["revision"].is_null());
        assert_eq!(page["counts"]["SPX-T203"], 1);
        assert_eq!(page["matched"], 0);
        assert_eq!(page["rows"], json!([]));
    }
    let detail = json(&["check", path, "--type-detail", "--json"], 1);
    assert_eq!(detail["code"], "SPX-T203");
}

#[test]
fn a_certain_stop_survives_without_explicit_contracts() {
    let root = TempDir::new("refuted-stop");
    let file = root.join("stop.spx");
    let path = file.to_str().unwrap();
    std::fs::write(
        &file,
        r#"module p.stops;
@id("avg") fn avg(total: i64, count: i64) -> i64 { total / count }
@id("app.main") fn main() -> i64 { let args = 0; avg(10, args) }
"#,
    )
    .unwrap();
    let plain = cli(&["check", path, "--json"], 0);
    let warning: Value =
        serde_json::from_slice(plain.stdout.split(|b| *b == b'\n').next().unwrap()).unwrap();
    assert_eq!(warning["code"], "SPX-S114");
    assert_eq!(
        cli(&["check", path, "--type-detail", "--json"], 0).stdout,
        plain.stdout
    );
    for mode in ["1", "runs"] {
        let page = json(
            &["check", path, "--diagnostics", mode, "--code", "SPX-S114"],
            0,
        );
        assert_eq!(page["matched"], 1);
        assert_eq!(expanded_diagnostic_rows(&page)[0][3], warning["message"]);
    }
}
