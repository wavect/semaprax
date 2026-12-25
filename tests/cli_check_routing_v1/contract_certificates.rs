//! `check --emit-certificate` and the certificates it writes (#3017).
use super::*;

const CERTIFIED: &str = r#"module p.cert;
@id("double") fn double(value: i64) -> i64 requires value >= 0 requires value <= 100
  ensures result == value * 2 ensures result < value
{ value + value }
@id("clamp") fn clamp(value: i64) -> i64 ensures result >= 0 { if value < 0 { 0 } else { value } }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn a_certificate_is_written_only_for_a_clause_that_holds() {
    let root = fixture();
    fs::write(root.join("cert.spx"), CERTIFIED).unwrap();
    let result = cli(&root, &["cert.spx", "--emit-certificate"]);
    assert!(result.status.success(), "{result:?}");
    let file: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(file["schema"], "semaprax.contract-certificate.v1");
    assert_eq!(file["rule"], "linear-paths.v1");
    let named: Vec<_> = file["certificates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["function"].as_str().unwrap(),
                row["clause"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(named, [("double", 0), ("clamp", 0)]);
    fs::remove_dir_all(root).unwrap();
}
