//! Guided record destructuring agrees with field projections.
use super::*;

#[test]
fn guided_destructured_policy_matches_field_projection() {
    let source = include_str!("../../../benchmarks/cross-language-v1/ailang/permissions.spx");
    let projected = r#"    match p.primary {
        Some(first) => match p.backup {
            Some(second) => !(first && second && p.admin),
            None => true,
        },
        None => true,
    }"#;
    let destructured = r#"    match p {
        Policy { primary, backup, admin } => match primary {
            Some(first) => match backup {
                Some(second) => !(first && second && admin),
                None => true,
            },
            None => true,
        },
    }"#;
    let changed = source.replace(projected, destructured);
    assert_ne!(source, changed);
    let first = temp_source::write_temp(source);
    let second = temp_source::write_temp(&changed);
    let run = |path: &Path, id: &str| -> Value {
        serde_json::from_str(&properties::reduce_guided(path, id, 7, 18, 8).unwrap()).unwrap()
    };
    for id in ["permissions.allowed", "permissions.faulty"] {
        let plain = run(&first, id);
        let pattern = run(&second, id);
        for field in [
            "mode",
            "domains",
            "total",
            "complete",
            "passed",
            "observation",
        ] {
            assert_eq!(plain[field], pattern[field], "{id} {field}");
        }
        assert_eq!(pattern["mode"], "product");
        assert_eq!(pattern["total"], "18");
        assert_eq!(pattern["complete"], true);
        if id == "permissions.faulty" {
            assert_eq!(pattern["observation"]["outcome"], "counterexample");
            assert_eq!(pattern["observation"]["case_index"], 17);
            assert_eq!(
                pattern["observation"]["original"]["arguments"],
                serde_json::json!([
                    {"name": "p", "value": "Policy { primary: Some(true), backup: Some(true), admin: true }"}
                ])
            );
        } else {
            assert_eq!(pattern["passed"], 18);
        }
    }
}
