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

#[test]
fn a_lock_pins_the_evidence_file_and_check_refuses_its_loss() {
    let root = fixture();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    fs::create_dir(root.join("src")).unwrap();
    for file in [
        "semaprax.toml",
        "src/app.spx",
        "src/core.spx",
        "src/tests.spx",
    ] {
        fs::copy(example.join(file), root.join(file)).unwrap();
    }
    let emitted = cli(&root, &[".", "--emit-certificate"]);
    assert!(emitted.status.success(), "{emitted:?}");
    fs::write(root.join("semaprax.proof.json"), &emitted.stdout).unwrap();
    let locked = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["lock", "--write"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(locked.status.success(), "{locked:?}");
    let lock = fs::read_to_string(root.join("semaprax.lock")).unwrap();
    assert!(lock.contains("\"evidence\""), "{lock}");
    assert!(cli(&root, &[]).status.success());
    fs::remove_file(root.join("semaprax.proof.json")).unwrap();
    let missing = cli(&root, &[]);
    assert!(!missing.status.success(), "{missing:?}");
    assert!(String::from_utf8_lossy(&missing.stderr).contains("SPX-J123"));
    fs::remove_dir_all(root).unwrap();
}
