//! `semaprax assurance-diff` contract clause (#2919) and effect call (#3016) reporting: spawns the real
//! binary over two sources and reads its `semaprax.assurance-policy-delta.v2`.

use std::process::Command;

use serde_json::{json, Value};

use crate::temp_source::write_temp;

const STRICT: [&str; 3] = [
    "require-static",
    "allow-runtime-guard",
    "allow-test-evidence",
];

fn module(declarations: &str) -> String {
    format!("module d.a;\n\n{declarations}\n\n@id(\"main\")\nfn main() -> i64 {{ 0 }}\n")
}

fn add(clauses: &str, body: &str) -> String {
    module(&format!(
        "@id(\"add\")\nfn add(left: i64, right: i64) -> i64\n{clauses}\n{{ {body} }}"
    ))
}

fn diff(base: &str, candidate: &str, profile: &str) -> Value {
    let (base, candidate) = (write_temp(base), write_temp(candidate));
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("assurance-diff")
        .args([&*base, &*candidate])
        .args(["--profile", profile])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema"], "semaprax.assurance-policy-delta.v2");
    report
}

/// Every strict profile gives `status`; `report-only` passes with equal facts.
fn judged(base: &str, candidate: &str, status: &str) -> Value {
    let reported = diff(base, candidate, "report-only");
    assert_eq!(reported["ci_status"], "pass");
    for profile in STRICT {
        let report = diff(base, candidate, profile);
        assert_eq!(report["ci_status"], status, "{profile}: {report}");
        assert_eq!(report["contracts"], reported["contracts"], "{profile}");
    }
    reported["contracts"].clone()
}

fn clause(index: usize, text: &str) -> Value {
    json!({ "index": index, "text": text })
}

fn assert_silent(contracts: &Value) {
    assert_eq!(contracts["functions"], json!([]));
    assert!(contracts["counts"]
        .as_object()
        .unwrap()
        .values()
        .all(|count| count == 0));
}

#[test]
fn strict_exits_nonzero_only_when_the_status_is_fail() {
    let base = write_temp(&add("    ensures result == left", "left"));
    let broken = write_temp(&add("    ensures true", "left"));
    let run = |candidate: &std::path::Path, options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("assurance-diff")
            .args([&*base, candidate])
            .args(options)
            .output()
            .unwrap()
    };
    for profile in STRICT {
        let plain = run(&broken, &["--profile", profile]);
        let strict = run(&broken, &["--strict", "--profile", profile]);
        assert_eq!(plain.status.code(), Some(0));
        assert_eq!(strict.status.code(), Some(1));
        assert_eq!(strict.stdout, plain.stdout);
        assert!(strict.stderr.is_empty());
        let same = run(&base, &["--profile", profile, "--strict"]);
        assert_eq!(same.status.code(), Some(0));
    }
    let reported = run(&broken, &["--profile", "report-only", "--strict"]);
    assert_eq!(reported.status.code(), Some(0));

    let twice = run(&base, &["--strict", "--profile", "report-only", "--strict"]);
    assert_eq!(twice.status.code(), Some(2));
    assert!(twice.stdout.is_empty());
}

#[test]
fn a_guarantee_replaced_by_true_is_reported_and_fails() {
    let contracts = judged(
        &add("    ensures result == left + right", "left + right"),
        &add("    ensures true", "left - right"),
        "fail",
    );
    assert_eq!(
        contracts,
        json!({
            "counts": {
                "added": 0, "changed": 1, "policy_violations": 1, "removed": 0, "weakened": 1
            },
            "functions": [{
                "base_name": "add",
                "candidate_name": "add",
                "clauses": [{
                    "base": clause(0, "result == left + right"),
                    "candidate": clause(0, "true"),
                    "change": "changed",
                    "kind": "ensures",
                    "policy_violation": true,
                    "weakened": true,
                }],
                "function": "kept",
                "stable_id": "add",
            }],
        })
    );
}

#[test]
fn removed_guarantees_and_functions_are_reported_and_fail() {
    let base = add(
        "    ensures result >= left\n    ensures result == left + right",
        "left + right",
    );
    // The first clause goes: the second must not be reported as changed.
    let contracts = judged(
        &base,
        &add("    ensures result == left + right", "left + right"),
        "fail",
    );
    let clauses = &contracts["functions"][0]["clauses"];
    assert_eq!(clauses.as_array().unwrap().len(), 1);
    assert_eq!(clauses[0]["change"], "removed");
    assert_eq!(clauses[0]["base"], clause(0, "result >= left"));
    assert_eq!(clauses[0]["candidate"], Value::Null);
    assert_eq!(clauses[0]["weakened"], true);

    let contracts = judged(&base, &module(""), "fail");
    let function = &contracts["functions"][0];
    assert_eq!(function["function"], "removed");
    assert_eq!(function["base_name"], "add");
    assert_eq!(function["candidate_name"], Value::Null);
    assert_eq!(contracts["counts"]["removed"], 2);
}

#[test]
fn a_changed_guarantee_fails_without_a_claim_of_weakness() {
    let contracts = judged(
        &add("    ensures result >= left", "left"),
        &add("    ensures result == left", "left"),
        "fail",
    );
    let changed = &contracts["functions"][0]["clauses"][0];
    assert_eq!(changed["change"], "changed");
    assert_eq!(changed["base"], clause(0, "result >= left"));
    assert_eq!(changed["candidate"], clause(0, "result == left"));
    assert_eq!(changed["weakened"], false);

    // Two clauses merged into one: neither half is certainly lost.
    let contracts = judged(
        &add(
            "    ensures result >= left\n    ensures result <= left",
            "left",
        ),
        &add("    ensures result >= left && result <= left", "left"),
        "fail",
    );
    assert_eq!(contracts["counts"]["changed"], 1);
    assert_eq!(contracts["counts"]["removed"], 1);
    assert_eq!(contracts["counts"]["weakened"], 0);
}

#[test]
fn requirements_fail_when_added_or_changed_but_not_when_removed() {
    let free = add("    ensures result == left", "left");
    let bound = add(
        "    requires right >= 0\n    ensures result == left",
        "left",
    );
    let tight = add(
        "    requires right >= 1\n    ensures result == left",
        "left",
    );

    let contracts = judged(&free, &bound, "fail");
    let added = &contracts["functions"][0]["clauses"][0];
    assert_eq!(added["kind"], "requires");
    assert_eq!(added["change"], "added");
    assert_eq!(added["base"], Value::Null);
    assert_eq!(added["candidate"], clause(0, "right >= 0"));
    assert_eq!(judged(&bound, &tight, "fail")["counts"]["changed"], 1);

    let contracts = judged(&bound, &free, "pass");
    assert_eq!(contracts["counts"]["removed"], 1);
    assert_eq!(contracts["counts"]["policy_violations"], 0);
}

#[test]
fn a_new_function_is_reported_without_a_contract_violation() {
    let report = diff(
        &module(""),
        &add("    requires left >= 0", "left"),
        "allow-runtime-guard",
    );
    assert_eq!(report["ci_status"], "pass");
    assert_eq!(report["contracts"]["functions"][0]["function"], "added");
    assert_eq!(report["contracts"]["counts"]["added"], 1);
}

#[test]
fn class_method_clauses_are_compared() {
    let class = |clause: &str| {
        module(&format!(
            "@id(\"counter\")\nclass Counter {{\n    @id(\"counter.value\")\n    value: i64,\n    \
             @id(\"counter.plus\")\n    fn plus(self, n: i64) -> i64 {clause} {{ n }}\n}}"
        ))
    };
    let contracts = judged(&class("ensures result == n"), &class(""), "fail");
    assert_eq!(contracts["functions"][0]["stable_id"], "counter.plus");
    assert_eq!(contracts["functions"][0]["base_name"], "Counter.plus");
}

#[test]
fn identical_reformatted_and_renamed_sources_are_silent() {
    let clauses = "    requires left >= 0\n    ensures result == left + right";
    let base = add(clauses, "left + right");
    assert_silent(&judged(&base, &base, "pass"));

    let reformatted = "module d.a;\n@id(\"main\") fn main() -> i64 { 0 }\n// moved\n\
        @id(\"add\") fn add(left:i64,right:i64)->i64 requires (left>=0)\n\n\
        ensures  result==(left+right) { left+right }\n";
    assert_silent(&judged(&base, reformatted, "pass"));

    let renamed = base.replace("fn add(", "fn sum(");
    assert_silent(&judged(&base, &renamed, "pass"));

    // The identity, not the name, ties the clauses of a renamed function.
    let contracts = judged(
        &base,
        &renamed.replace("ensures result == left + right", "ensures true"),
        "fail",
    );
    let function = &contracts["functions"][0];
    assert_eq!(function["stable_id"], "add");
    assert_eq!(function["base_name"], "add");
    assert_eq!(function["candidate_name"], "sum");
    assert_eq!(function["function"], "kept");
}

fn print(channel: &str, text: &str) -> String {
    format!(
        "    let {text} = \"{text}\";\n    \
         let {text}_size = {channel}_append(str_as_bytes(string_as_str({text})));\n"
    )
}

fn greeting(body: &str) -> String {
    let effects = "process.stderr.write, process.stdout.write";
    format!(
        "module d.a;\n\npermit {{ {effects} }}\n\n\
         @id(\"say\")\nfn say(first: bool) -> i64\n    uses {{ {effects} }}\n{{\n\
         {body}    0\n}}\n\n@id(\"main\")\nfn main() -> i64 {{ 0 }}\n"
    )
}

#[test]
fn effects_and_effect_calls_are_reported_per_function_without_failing() {
    let once = greeting(&print("stdout", "one"));
    let twice = greeting(&(print("stdout", "one") + &print("stdout", "two")));
    let row = |added: Value, removed: Value| {
        json!({
            "base_name": "say",
            "candidate_name": "say",
            "function": "kept",
            "stable_id": "say",
            "effects": { "added": [], "removed": [] },
            "calls": { "added": added, "removed": removed, "reordered": false },
        })
    };
    let one = json!([{ "call": "stdout_write", "count": 1 }]);
    for (base, candidate, expected) in [
        (&once, &twice, row(one.clone(), json!([]))),
        (&twice, &once, row(json!([]), one.clone())),
    ] {
        for profile in STRICT {
            let report = diff(base, candidate, profile);
            assert_eq!(report["ci_status"], "pass", "{report}");
            assert_eq!(report["effects"]["functions"], json!([expected]));
        }
    }
    let other_text = greeting(&print("stdout", "other"));
    let same = diff(&once, &other_text, "report-only");
    assert_eq!(same["effects"]["functions"], json!([]));

    // `loud` gains two effects and a call of a function that declares them.
    let caller = |uses: &str, value: &str| {
        format!("{once}\n@id(\"loud\")\nfn loud() -> i64\n{uses}{{\n    {value}\n}}\n")
    };
    let uses = "    uses { process.stderr.write, process.stdout.write }\n";
    let report = diff(&caller("", "0"), &caller(uses, "say(true)"), "report-only");
    let loud = &report["effects"]["functions"][0];
    assert_eq!(loud["stable_id"], "loud", "{report}");
    assert_eq!(
        loud["effects"]["added"],
        json!(["process.stderr.write", "process.stdout.write"])
    );
    assert_eq!(
        loud["calls"]["added"],
        json!([{ "call": "@say", "count": 1 }])
    );
    assert_eq!(report["effects"]["counts"]["added_calls"], 1);
}

#[test]
fn the_same_effect_calls_in_another_order_are_reported() {
    let (out, err) = (print("stdout", "one"), print("stderr", "two"));
    let base = greeting(&format!("{out}{err}"));
    let candidate = greeting(&format!("{err}{out}"));
    let report = diff(&base, &candidate, "report-only");
    assert_eq!(
        report["effects"]["functions"][0]["calls"],
        json!({ "added": [], "removed": [], "reordered": true })
    );
}
