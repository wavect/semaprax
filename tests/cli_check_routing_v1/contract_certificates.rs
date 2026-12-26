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
    let write_lock = || {
        let locked = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(["lock", "--write"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(locked.status.success(), "{locked:?}");
    };
    let sarif = |exit| {
        let output = cli(&root, &[".", "--sarif"]);
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["version"], "2.1.0");
        let rows = report["runs"][0]["results"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .any(|row| row["ruleId"] == "SPX-J123" && row["level"] == "error"),
            exit == 1,
            "{report}"
        );
    };
    // Without an evidence pin the certificate file is optional.
    write_lock();
    let unpinned = fs::read_to_string(root.join("semaprax.lock")).unwrap();
    assert!(!unpinned.contains("\"evidence\""), "{unpinned}");
    assert!(cli(&root, &[]).status.success());
    sarif(0);
    let emitted = cli(&root, &[".", "--emit-certificate"]);
    assert!(emitted.status.success(), "{emitted:?}");
    fs::write(root.join("semaprax.proof.json"), &emitted.stdout).unwrap();
    write_lock();
    let lock = fs::read_to_string(root.join("semaprax.lock")).unwrap();
    assert!(lock.contains("\"evidence\""), "{lock}");
    assert!(cli(&root, &[]).status.success());
    sarif(0);
    // The certificate still replays, but the lock pins its exact bytes.
    let mut changed = emitted.stdout;
    changed.push(b'\n');
    fs::write(root.join("semaprax.proof.json"), changed).unwrap();
    assert_eq!(cli(&root, &[]).status.code(), Some(1));
    sarif(1);
    fs::remove_file(root.join("semaprax.proof.json")).unwrap();
    let missing = cli(&root, &[]);
    assert!(!missing.status.success(), "{missing:?}");
    assert!(String::from_utf8_lossy(&missing.stderr).contains("SPX-J123"));
    sarif(1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn replay_only_names_each_clause_without_a_certificate() {
    let root = fixture();
    fs::write(root.join("cert.spx"), CERTIFIED).unwrap();
    let emitted = cli(&root, &["cert.spx", "--emit-certificate"]);
    let stored = root.join("cert.spx.proof.json");
    fs::write(&stored, &emitted.stdout).unwrap();
    let replay = cli(&root, &["cert.spx", "--replay-only"]);
    assert_eq!(replay.status.code(), Some(1), "{replay:?}");
    let text = String::from_utf8(replay.stdout).unwrap();
    assert!(
        text.contains("replayed: double ensures[0] result == value * 2"),
        "{text}"
    );
    assert!(
        text.contains("replayed: clamp ensures[0] result >= 0"),
        "{text}"
    );
    assert!(
        text.contains("no certificate: double ensures[1] result < value"),
        "{text}"
    );
    // A changed source makes the stored certificates stale.
    fs::write(root.join("cert.spx"), CERTIFIED.replace("<= 100", "<= 200")).unwrap();
    let stale = cli(&root, &["cert.spx", "--replay-only"]);
    assert_eq!(stale.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&stale.stderr).contains("stale certificate"));
    // Without the combinations the addition no longer comes out.
    fs::write(root.join("cert.spx"), CERTIFIED).unwrap();
    let mut file: serde_json::Value = serde_json::from_slice(&emitted.stdout).unwrap();
    for obligation in file["certificates"][0]["obligations"]
        .as_array_mut()
        .unwrap()
    {
        obligation["facts"] = serde_json::json!([]);
        obligation["goal"] = serde_json::json!(0);
    }
    fs::write(&stored, file.to_string()).unwrap();
    let failing = cli(&root, &["cert.spx", "--replay-only"]);
    assert!(String::from_utf8_lossy(&failing.stderr).contains("fails to replay"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_bound_implementation_may_not_state_a_weaker_contract() {
    const BOUND: &str = r#"
@id("calculator.iface")
fn iface_double(x: i64) -> i64
    requires x >= 0
    requires x <= 100
    ensures result >= x
{
    x + x
}

@id("calculator.strong")
fn strong_double(x: i64) -> i64
    requires x >= 0 - 5
    requires x <= 1000
    ensures result == x + x
{
    x + x
}

@id("calculator.weak")
fn weak_double(x: i64) -> i64
    requires x >= 1
    requires x <= 1000
    ensures result >= 0
{
    x + x
}
"#;
    let root = fixture();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    fs::create_dir(root.join("src")).unwrap();
    for file in ["src/app.spx", "src/core.spx", "src/tests.spx"] {
        fs::copy(example.join(file), root.join(file)).unwrap();
    }
    let core = fs::read_to_string(root.join("src/core.spx")).unwrap();
    fs::write(root.join("src/core.spx"), core + BOUND).unwrap();
    let manifest = |implementation: &str| {
        format!(
            "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"calculator\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"calculator.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"calculator.tests\"]\n\n[exports]\nweb = [\"calculator.add\", \"calculator.divide\", \"calculator.is-negative\", \"calculator.multiply\", \"calculator.not\", \"calculator.subtract\"]\n\n[interfaces]\ncalculator.iface = \"{implementation}\"\n"
        )
    };
    fs::write(root.join("semaprax.toml"), manifest("calculator.strong")).unwrap();
    let accepted = cli(&root, &[]);
    assert!(accepted.status.success(), "{accepted:?}");
    fs::write(root.join("semaprax.toml"), manifest("calculator.weak")).unwrap();
    let refused = cli(&root, &[]);
    assert!(!refused.status.success(), "{refused:?}");
    let text = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(text.contains("SPX-J146"), "{text}");
    assert!(text.contains("requires[0] may refuse"), "{text}");
    assert!(text.contains("ensures[0] is not implied"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn match_and_callee_contracts_are_certified_and_the_rest_is_named() {
    const WIDER: &str = r#"module p.wide;
@id("tier") fn tier(code: i64) -> i64 ensures result >= 1 ensures result <= 3 {
    match code { 0 => 1, 1 | 2 => 2, _ => 3, }
}
@id("inc") fn inc(v: i64) -> i64 requires v < 100 ensures result == v + 1 { v + 1 }
@id("twice") fn twice(v: i64) -> i64 requires v < 10 ensures result == v + 2 { inc(inc(v)) }
@id("digit") fn digit(v: i64) -> i64 requires v >= 0 ensures result < 10 { v % 10 }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let root = fixture();
    fs::write(root.join("wide.spx"), WIDER).unwrap();
    let emitted = cli(&root, &["wide.spx", "--emit-certificate"]);
    assert!(emitted.status.success(), "{emitted:?}");
    let file: serde_json::Value = serde_json::from_slice(&emitted.stdout).unwrap();
    let rows = file["certificates"].as_array().unwrap();
    let named: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row["function"].as_str().unwrap(),
                row["clause"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(named, [("tier", 0), ("tier", 1), ("inc", 0), ("twice", 0)]);
    let assumed: Vec<_> = rows[3]["assumes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["function"].as_str().unwrap(),
                row["phase"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(assumed, [("inc", "ensures"), ("inc", "requires")]);
    // The interval rule proves `digit`, which `linear-paths.v1` cannot show.
    assert_eq!(file["left_out"][0]["function"], "digit", "{file}");
    let stderr = String::from_utf8_lossy(&emitted.stderr);
    assert!(
        stderr.contains("no certificate: digit ensures[0], proved by body_"),
        "{stderr}"
    );
    fs::write(root.join("wide.spx.proof.json"), &emitted.stdout).unwrap();
    let replay = cli(&root, &["wide.spx", "--replay-only"]);
    let text = String::from_utf8(replay.stdout).unwrap();
    assert!(text.contains("assumes: inc ensures[0]"), "{text}");
    assert!(
        text.contains("no certificate: digit ensures[0] result < 10"),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

const LOOPED: &str = r#"module p.looped;
@id("count") fn count(n: i64) -> i64 requires n >= 0 requires n <= 1000 ensures result == n
{ let mut i = 0; while i < n { i = i + 1; } i }
@id("pairs") fn pairs(n: i64) -> i64 requires n >= 0 requires n <= 1000 ensures result == n + n
{ let mut i = 0; let mut twice = 0; while i < n { i = i + 1; twice = twice + 2; } twice }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn a_loop_head_is_listed_and_a_forged_one_is_refused() {
    let root = fixture();
    fs::write(root.join("looped.spx"), LOOPED).unwrap();
    let emitted = cli(&root, &["looped.spx", "--emit-certificate"]);
    assert!(emitted.status.success(), "{emitted:?}");
    let file: serde_json::Value = serde_json::from_slice(&emitted.stdout).unwrap();
    assert_eq!(file["certificates"].as_array().unwrap().len(), 2, "{file}");
    let head = &file["certificates"][0]["loops"][0];
    assert!(!head["changed"].as_array().unwrap().is_empty(), "{file}");
    assert!(!head["facts"].as_array().unwrap().is_empty(), "{file}");
    let stored = root.join("looped.spx.proof.json");
    fs::write(&stored, &emitted.stdout).unwrap();
    let replay = cli(&root, &["looped.spx", "--replay-only"]);
    assert!(replay.status.success(), "{replay:?}");

    let refused = |forge: &dyn Fn(&mut serde_json::Value)| {
        let mut forged = file.clone();
        forge(&mut forged["certificates"][0]["loops"][0]);
        fs::write(&stored, forged.to_string()).unwrap();
        let result = cli(&root, &["looped.spx", "--replay-only"]);
        assert_eq!(result.status.code(), Some(1), "{forged}");
        let text = String::from_utf8_lossy(&result.stderr).into_owned();
        assert!(text.contains("fails to replay"), "{forged}\n{text}");
    };
    // A stronger fact than the loop keeps.
    refused(&|head| {
        for fact in head["facts"].as_array_mut().unwrap() {
            let constant = fact["constant"].as_i64().unwrap();
            fact["constant"] = serde_json::json!(constant + 1);
        }
    });
    // A variable that the body assigns, left out.
    refused(&|head| head["changed"] = serde_json::json!([]));
    // Names and loops that do not exist.
    refused(&|head| head["facts"][0]["terms"][0][0] = serde_json::json!("nothing"));
    refused(&|head| head["changed"] = serde_json::json!(["nothing"]));
    refused(&|head| head["loop"] = serde_json::json!("nothing"));
    fs::remove_dir_all(root).unwrap();
}
