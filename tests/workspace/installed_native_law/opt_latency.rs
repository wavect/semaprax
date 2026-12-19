use super::*;
use semaprax::project::install_host_strict_law_policy;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

#[test]
#[ignore = "explicit installed Z3 and two prebuilt binaries, serial latency experiment"]
fn selected_law_edit_times() {
    let project = native_project("opt-latency", "n + 0 == n");
    let law_source = "module fresh.laws;\n@id(\"fresh.law.seventeen\")\nlaw contract \"fresh.seventeen\" ensures (a: i64, result: i64)\n result == a + 17\n evidence smt_proved;\n";
    let canonical_law = semaprax::native_law_source::canonical(
        &semaprax::native_law_source::parse(law_source, "src/contracts.spx").unwrap(),
    );
    std::fs::write(project.path().join("src/contracts.spx"), canonical_law).unwrap();
    let bad = semaprax::format::canonical(&semaprax::parse(
        "module app.fresh; @id(\"fresh.seventeen\") fn seventeen(a: i64) -> i64 requires a >= 0 requires a <= 100 ensures result == a + 17 { a + 16 } @id(\"fresh.main\") fn main() -> i64 { seventeen(0) }",
        "src/app.spx",
    ).unwrap());
    std::fs::write(project.path().join("src/app.spx"), &bad).unwrap();
    let revision = project.revision();
    let laws = LawSet::derive(&revision, "law12-cli-v1", revision.law_modules().to_vec()).unwrap();
    let tool = provisioned(&project, ToolKind::Z3);
    let policy = StrictLawPolicy::new(
        laws,
        BTreeMap::from([(
            "fresh.law.seventeen".into(),
            RequiredLawEvidence::PinnedSmtSource {
                toolchain: tool.expected_version().into(),
                accepted_translation: semaprax::assurance_manifest::smt_discharge::BOUNDS_V1.into(),
            },
        )]),
    )
    .unwrap();
    let manifest = project.manifest();
    install_host_strict_law_policy(&manifest, &policy, vec!["fresh.seventeen".into()]).unwrap();
    let common = [
        "project-proof-check".to_owned(),
        manifest.display().to_string(),
        "--workflow".into(),
        "detail".into(),
        "--law".into(),
        "fresh.law.seventeen".into(),
        "--tool".into(),
        "z3".into(),
        "--executable".into(),
        std::env::var("SEMAPRAX_LAW_Z3").unwrap(),
        "--version-line".into(),
        std::env::var("SEMAPRAX_LAW_Z3_VERSION").unwrap(),
        "--host-profile".into(),
        "trusted-local".into(),
        "--source".into(),
        "src/app.spx".into(),
        "--declaration".into(),
        "fresh.seventeen".into(),
        "--ensures".into(),
        "0".into(),
    ];
    let setup = Instant::now();
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_semapraxd"))
        .args(["--stdio", "--allow-project-law-workflow", "--manifest-path"])
        .arg(&manifest)
        .args(["--law-tool", "z3", "--law-executable"])
        .arg(std::env::var("SEMAPRAX_LAW_Z3").unwrap())
        .arg("--law-version-line")
        .arg(std::env::var("SEMAPRAX_LAW_Z3_VERSION").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = daemon.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(daemon.stdout.take().unwrap());
    let mut call = |id: u64, method: &str, params: serde_json::Value| {
        let request = serde_json::json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        input
            .write_all(serde_json::to_string(&request).unwrap().as_bytes())
            .unwrap();
        input.write_all(b"\n").unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert!(
            output.read_line(&mut line).unwrap() > 0,
            "selected law daemon exited"
        );
        serde_json::from_str::<serde_json::Value>(&line).unwrap()
    };
    assert_eq!(
        call(1, "protocol", json!({}))["result"]["protocol"],
        "semaprax.agent-transport.v7"
    );
    eprintln!("startup_us={}", setup.elapsed().as_micros());
    let mut last = Value::Null;
    let params = |revision: &Value| {
        json!({
            "candidate_revision":revision,"law_id":"fresh.law.seventeen","view":"detail",
            "source":"src/app.spx","declaration":"fresh.seventeen","ensures_index":0
        })
    };
    let fixed = bad.replace("a + 16", "a + 17");
    for i in 0..62 {
        let repaired = i % 2 == 1;
        std::fs::write(
            project.path().join("src/app.spx"),
            if repaired { &fixed } else { &bad },
        )
        .unwrap();
        let start = Instant::now();
        let status = call(10 * i + 2, "law/status", json!({}));
        let status_us = start.elapsed().as_micros();
        let revision = &status["result"]["candidate_revision"];
        assert_ne!(*revision, last);
        let check = Instant::now();
        let response = call(10 * i + 3, "law/check", params(revision));
        let check_us = check.elapsed().as_micros();
        let result = &response["result"];
        assert_eq!(result["view"]["accepted"], repaired, "{response}");
        let cold = Instant::now();
        let cli = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(&common)
            .output()
            .unwrap();
        let cli_us = cold.elapsed().as_micros();
        assert_eq!(cli.status.success(), repaired, "{:?}", cli.stderr);
        let fresh: Value = serde_json::from_slice(&cli.stdout).unwrap();
        assert_eq!(result, &fresh);
        eprintln!(
            "law,{i},{repaired},{status_us},{check_us},{cli_us},{}",
            result["work"]["reserved_solver_queries"]
        );
        if i == 1 {
            let stale = call(17, "law/check", params(&last));
            assert_eq!(stale["result"]["proof_attempt"]["outcome"], "stale");
            assert_eq!(stale["result"]["work"]["reserved_solver_queries"], 0);
        }
        last = revision.clone();
    }
    call(900, "shutdown", json!({}));
    drop(input);
    assert!(daemon.wait().unwrap().success());
}
