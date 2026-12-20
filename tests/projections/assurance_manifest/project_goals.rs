use crate::calculator_project::calculator;
use semaprax::assurance_manifest::{obligation_id, ObligationKind};
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn invoke(root: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(root)
        .args(["project-assurance-manifest", "semaprax.toml"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn report(output: Output, code: i32) -> Value {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert!(output.stdout.ends_with(b"\n") && output.stdout.len() <= 1 << 20);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn catalog(root: &Path) -> Value {
    let doc = report(invoke(root, &["--goal-catalog", "--json"], b""), 0);
    assert_eq!(doc["schema"], "semaprax.project-goal-catalog.v1");
    doc
}

fn request(catalog: &Value) -> Value {
    json!({"schema":"semaprax.project-goals.v1","project_revision":catalog["project_revision"],
        "goals":[{"id":"arithmetic.safe","title":"Reject division by zero",
        "verified_by":[catalog["contracts"][0]["selector"]]}]})
}

fn review(root: &Path, request: &Value, strict: bool, code: i32) -> Value {
    let args = if strict {
        &["--goals", "--strict", "--json"][..]
    } else {
        &["--goals", "--json"]
    };
    let doc = report(invoke(root, args, request.to_string().as_bytes()), code);
    assert_eq!(doc["schema"], "semaprax.project-goal-report.v1");
    doc
}

#[test]
fn selected_provider_uses_the_project_obligation_once_and_keeps_runtime_evidence_distinct() {
    let root = calculator("goals-catalog");
    let catalog = catalog(&root);
    assert_eq!(catalog["contracts"].as_array().unwrap().len(), 1);
    let contract = &catalog["contracts"][0];
    assert_eq!(
        contract["selector"],
        json!({"declaration_id":"calculator.divide","kind":"precondition","index":0,"minimum_class":"runtime_guarded"})
    );
    assert_eq!(contract["source_path"], "src/core.spx");
    assert_eq!(
        contract["hir_views"],
        json!(["entry", "public_api", "test"])
    );
    assert_eq!(
        contract["obligation_id"],
        obligation_id(
            ObligationKind::Precondition,
            "calculator.divide",
            "require:0"
        )
    );
    let assurance = report(invoke(&root, &[], b""), 0);
    assert_eq!(assurance["payload_digest"], catalog["assurance_digest"]);
    assert!(assurance["payload"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["path"] == contract["source_path"]
            && r["source_digest"] == contract["source_digest"]));
    let mut req = request(&catalog);
    let ok = review(&root, &req, true, 0);
    assert_eq!(ok["strict_passed"], true);
    assert_eq!(ok["goals"][0]["satisfaction"], "satisfied");
    assert_eq!(
        ok["coverage"]["contracts"][0]["goal_ids"],
        json!(["arithmetic.safe"])
    );
    req["goals"][0]["verified_by"][0]["minimum_class"] = json!("theorem_proved");
    let unmet = review(&root, &req, true, 1);
    assert_eq!(unmet, review(&root, &req, false, 0));
    assert_eq!(unmet["goals"][0]["satisfaction"], "failed");
    assert_eq!(unmet["goals"][0]["criteria"][0]["status"], "unmet");
    assert_eq!(
        unmet["goals"][0]["criteria"][0]["classification"],
        "runtime_guarded"
    );
    assert_eq!(unmet["coverage"]["unlinked"], json!([]));
}

#[test]
fn repeated_clauses_are_distinct_and_reverse_links_and_verdicts_are_order_independent() {
    let root = calculator("goals-multiple");
    let path = root.join("src/core.spx");
    let text = std::fs::read_to_string(&path).unwrap().replace(
        "requires right != 0",
        "requires right != 0\n    requires left != 0\n    ensures result == result",
    );
    std::fs::write(&path, semaprax::parse_canonical(&text, &path).unwrap().1).unwrap();
    let catalog = catalog(&root);
    let contracts = catalog["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 3);
    for (kind, index) in [
        ("precondition", 0),
        ("precondition", 1),
        ("postcondition", 0),
    ] {
        assert!(contracts
            .iter()
            .any(|c| c["selector"]["kind"] == kind && c["selector"]["index"] == index));
    }
    let mut req = request(&catalog);
    let gaps = review(&root, &req, true, 1);
    assert_eq!(gaps["goals"][0]["satisfaction"], "satisfied");
    assert_eq!(gaps["coverage"]["unlinked"].as_array().unwrap().len(), 2);
    let mut all: Vec<_> = contracts.iter().map(|c| c["selector"].clone()).collect();
    all[1]["minimum_class"] = json!("compiler_proved");
    req["goals"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"all","title":"All clauses","verified_by":all}));
    let partial = review(&root, &req, true, 1);
    assert_eq!(partial["goals"][0]["satisfaction"], "partial");
    assert_eq!(
        partial["coverage"]["contracts"][0]["goal_ids"],
        json!(["all", "arithmetic.safe"])
    );
    req["goals"][1]["verified_by"]
        .as_array_mut()
        .unwrap()
        .reverse();
    req["goals"].as_array_mut().unwrap().reverse();
    assert_eq!(partial, review(&root, &req, true, 1));
}

#[test]
fn revision_drift_cannot_satisfy_or_account_for_a_reused_locator() {
    let root = calculator("goals-stale");
    let before = catalog(&root);
    let mut req = request(&before);
    let path = root.join("src/core.spx");
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("requires right != 0", "requires right > 0");
    std::fs::write(&path, &text).unwrap();
    let current = catalog(&root);
    assert_eq!(
        current["contracts"][0]["obligation_id"],
        before["contracts"][0]["obligation_id"]
    );
    assert_ne!(current["project_revision"], before["project_revision"]);
    let stale = review(&root, &req, true, 1);
    assert_eq!(stale["goals"][0]["satisfaction"], "stale");
    assert!(stale["goals"][0]["criteria"][0]["classification"].is_null());
    assert_eq!(
        stale["coverage"]["unlinked"],
        json!([current["contracts"][0]["obligation_id"]])
    );
    req["project_revision"] = current["project_revision"].clone();
    req["goals"][0]["verified_by"][0]["index"] = json!(9);
    let missing = review(&root, &req, true, 1);
    assert_eq!(missing["goals"][0]["criteria"][0]["status"], "dangling");
    assert_eq!(std::fs::read_to_string(path).unwrap(), text);
}

#[test]
fn unselected_source_functions_remain_visible_gaps_without_synthetic_evidence() {
    let root = calculator("goals-unselected");
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"src/tests.spx\"]",
        "\"src/extra.spx\", \"src/tests.spx\"]",
    );
    std::fs::write(&manifest, text).unwrap();
    let path = root.join("src/extra.spx");
    let source="module calculator.extra; @id(\"extra.id\") fn identity(x:i64)->i64 ensures result == x { x }";
    std::fs::write(&path, semaprax::parse_canonical(source, &path).unwrap().1).unwrap();
    let cat = catalog(&root);
    assert_eq!(
        cat["coverage"]["unselected_source_function_ids"],
        json!(["extra.id"])
    );
    let result = review(&root, &request(&cat), true, 1);
    assert_eq!(result["goals"][0]["satisfaction"], "satisfied");
    assert_eq!(result["coverage"]["unlinked"], json!([]));
    assert_eq!(result["strict_passed"], false);
}

#[test]
fn malformed_forged_duplicate_or_overbound_links_cannot_be_authority() {
    let root = calculator("goals-denied");
    let original = request(&catalog(&root));
    let mut cases = Vec::new();
    for (pointer, value, code) in [
        ("/goals", json!([]), "SPX-Z401"),
        ("/goals/0/id", json!("  "), "SPX-Z401"),
        ("/goals/0/verified_by", json!([]), "SPX-Z401"),
        ("/goals/0/verified_by/0/kind", json!("function"), "SPX-Z401"),
        (
            "/goals/0/verified_by/0/minimum_class",
            json!("proved"),
            "SPX-Z401",
        ),
        (
            "/goals/0/verified_by/0",
            json!(["calculator.divide", "precondition", 0, "runtime_guarded"]),
            "SPX-Z401",
        ),
        (
            "/goals",
            json!([original["goals"][0], original["goals"][0]]),
            "SPX-Z403",
        ),
        (
            "/goals/0/verified_by",
            json!(vec![original["goals"][0]["verified_by"][0].clone(); 2]),
            "SPX-Z403",
        ),
        (
            "/goals/0/verified_by",
            json!(vec![original["goals"][0]["verified_by"][0].clone(); 257]),
            "SPX-Z402",
        ),
    ] {
        let mut bad = original.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        cases.push((bad.to_string(), code));
    }
    let mut forged = original.clone();
    forged["goals"][0]["verified_by"][0]["classification"] = json!("theorem_proved");
    cases.push((forged.to_string(), "SPX-Z401"));
    cases.push((
        original
            .to_string()
            .replace("\"index\":", "\"index\":0,\"index\":"),
        "SPX-Z401",
    ));
    for (bad, code) in cases {
        let out = invoke(&root, &["--goals", "--json"], bad.as_bytes());
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(code),
            "{out:?}"
        );
    }
    for args in [
        &["--goal-catalog", "--strict", "--json"][..],
        &["--goals"],
        &["--goals", "--json", "--strict"],
    ] {
        let out = invoke(&root, args, b"");
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}
