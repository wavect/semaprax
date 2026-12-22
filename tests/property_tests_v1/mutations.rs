use super::*;

const FLAG: &str = "--mutate-results";

fn mutate(declaration: &str, flags: &[&str], code: i32) -> Value {
    let path = guided_source(declaration);
    let mut args = vec![FLAG, "--strict"];
    args.extend_from_slice(flags);
    let bytes = guided_cli(&path, &args, code).stdout;
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report["schema"], "semaprax.property-mutations.v1");
    assert_eq!(report["authority"], "none");
    let audit = &report["mutations"];
    let classified: u64 = ["rejected", "survived", "inconclusive"]
        .iter()
        .map(|&field| audit[field].as_u64().unwrap())
        .sum();
    assert_eq!(audit["attempted"], classified);
    report
}

#[test]
fn guided_mutations_partition_first_false_clauses_and_retain_actual_results() {
    let exact = mutate(
        "(x: i64) -> i64 requires x >= 40001 && x <= 40003
        ensures result >= x ensures result == x + 1 { x + 1 }",
        &[],
        0,
    );
    assert_eq!(exact["passed"], 3);
    assert_eq!(exact["mutations"]["rejected"], 21);
    assert_eq!(
        exact["mutations"]["by_clause"],
        serde_json::json!({"0":12,"1":9})
    );
    assert!(exact["mutations"]["first_survivor"].is_null());
    let weak = mutate(
        "(x: i64) -> i64 requires x >= 40001 && x <= 40003
        ensures result >= x { x + 1 }",
        &[],
        3,
    );
    assert_eq!(weak["passed"], 3);
    assert_eq!(weak["mutations"]["survived"], 9);
    assert_eq!(
        weak["mutations"]["first_survivor"],
        serde_json::json!({
            "arguments":[{"name":"x","value":"40001"}],
            "case_index":0,"actual":"40002","alternate":"40001"
        })
    );
}

#[test]
fn guided_mutations_bind_boolean_complements_and_skip_rejected_inputs() {
    let r = mutate(
        "(x: bool) -> bool ensures result == !x { !x }",
        &["--max-probes", "2"],
        0,
    );
    assert_eq!(r["mutations"]["rejected"], 2);
    assert_eq!(r["mutations"]["probe_limit"], false);
    let r = mutate("(x: bool) -> bool requires x ensures true { x }", &[], 3);
    assert_eq!(r["mutations"]["attempted"], 1);
    assert_eq!(r["mutations"]["first_survivor"]["alternate"], "false");
    let r = mutate("(x: bool) -> bool ensures result == x { !x }", &[], 3);
    assert_eq!(r["observation"]["outcome"], "counterexample");
    assert_eq!(r["mutations"]["attempted"], 0);
    let r = mutate(
        "(x: i64) -> i64 requires x == 4 && x % 2 == 1 ensures true { x }",
        &[],
        4,
    );
    assert_eq!(r["filtered"], 1);
    assert_eq!(r["mutations"]["attempted"], 0);
}

#[test]
fn guided_mutations_runtime_errors_never_count_as_clause_rejections() {
    let r = mutate("() -> i64 ensures 1 / result == 1 { 1 }", &[], 4);
    assert_eq!(r["passed"], 1);
    assert_eq!(r["runtime"], 0);
    let m = &r["mutations"];
    assert_eq!(m["inconclusive"], 1);
    assert_eq!(m["first_inconclusive"]["reason"], "division_by_zero");
    assert_eq!(m["first_inconclusive"]["alternate"], "0");
    assert_eq!(m["rejected"], 4);
    let r = mutate(
        "() -> i64 ensures result != 0 && 1 / result == 1 { 1 }",
        &[],
        0,
    );
    assert_eq!(r["mutations"]["inconclusive"], 0);
    assert_eq!(r["mutations"]["rejected"], 5);
}

#[test]
fn guided_mutations_budget_sampling_empty_and_unsupported_are_open() {
    let boolean = "(x: bool) -> bool ensures result == x { x }";
    for cap in ["0", "1"] {
        let r = mutate(boolean, &["--max-probes", cap], 4);
        assert_eq!(r["mutations"]["probe_limit"], true);
        assert_eq!(r["passed"], 2);
    }
    let r = mutate(
        "(x: i64) -> i64 ensures result == x { x }",
        &["--max-cases", "2"],
        4,
    );
    assert_eq!(r["complete"], false);
    assert_eq!(r["mutations"]["survived"], 0);
    for declaration in [
        "(x: bool) -> bool requires x && !x ensures true { x }",
        "() -> i32 ensures result == 1i32 { 1i32 }",
        "() -> bool { true }",
        "(x: i64) -> i64 requires x == 0 ensures true { 1 / x }",
    ] {
        let r = mutate(declaration, &[], 4);
        assert_eq!(r["mutations"]["attempted"], 0);
    }
}

#[test]
fn guided_mutations_brief_and_replay_authenticate_the_complete_search() {
    let path = guided_source("(x: bool) -> bool ensures true { x }");
    let prior = std::fs::read(&path).unwrap();
    let full = guided_cli(&path, &[FLAG], 0).stdout;
    let digest = semaprax::audit_capsule::sha256_digest(&full);
    let brief = guided_cli(&path, &[FLAG, "--brief", "--strict"], 3).stdout;
    let row: Value = serde_json::from_slice(&brief).unwrap();
    assert_eq!(row["schema"], "semaprax.property-mutations-brief.v1");
    assert_eq!(row["evidence"], digest);
    assert_eq!(row["outcome"], "survivor");
    assert_eq!(row["witness"]["actual"], "false");
    assert_eq!(row["witness"]["alternate"], "true");
    assert_eq!(
        guided_cli(&path, &[FLAG, "--expand", &digest, "--strict"], 3).stdout,
        full
    );
    let receipt = temp_source::write_temp(std::str::from_utf8(&full).unwrap());
    let receipt_name = receipt.to_str().unwrap();
    assert_eq!(
        guided_cli(&path, &[FLAG, "--verify", receipt_name, "--brief"], 0).stdout,
        brief
    );
    assert!(guided_cli(&path, &["--verify", receipt_name], 1)
        .stdout
        .is_empty());
    assert!(
        guided_cli(&path, &[FLAG, "--max-probes", "1", "--expand", &digest], 1)
            .stdout
            .is_empty()
    );
    assert!(guided_cli(&path, &[FLAG, FLAG], 2).stdout.is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), prior);
    std::fs::write(&path, [prior.as_slice(), b"\n"].concat()).unwrap();
    assert!(guided_cli(&path, &[FLAG, "--verify", receipt_name], 1)
        .stdout
        .is_empty());
}
