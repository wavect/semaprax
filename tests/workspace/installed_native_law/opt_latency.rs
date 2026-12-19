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

#[test]
#[ignore = "explicit local Z3, selected proof redaction and source-goal binding"]
fn strict_delta_checked_attempts_bind_the_source_slot() {
    use semaprax::assurance_manifest::law_set::installed_workflow::{
        check_with_snapshot, Request, SourceGoal, View,
    };
    let project = fresh_project("snapshot-attempt", false);
    let load = || project.revision();
    let revision = load();
    let set = laws(&revision, ToolKind::Z3);
    let law = "fresh.law.seventeen";
    let tool = provisioned(&project, ToolKind::Z3);
    let policy = StrictLawPolicy::new(
        set.clone(),
        BTreeMap::from([(law.into(), requirement(&tool))]),
    )
    .unwrap();
    let request = |index| Request {
        law_id: law,
        source_goal: Some(SourceGoal {
            path: "src/app.spx",
            declaration: "fresh.seventeen",
            ensures_index: index,
        }),
        view: View::Detail,
        max_bytes: 65536,
        show_witness_values: false,
        expected_candidate_revision: None,
    };
    assert!(check_with_snapshot(&revision, &set, &policy, &tool, &request(1)).is_err());
    assert_eq!(tool.work_snapshot().reserved_solver_queries, 0);
    let (ok, before) = check_with_snapshot(&revision, &set, &policy, &tool, &request(0)).unwrap();
    assert!(ok.accepted);
    let file = project.path().join("src/app.spx");
    let original = std::fs::read_to_string(&file).unwrap();
    let edited = original.replacen("\n    a + 17\n", "\n    a + 16\n", 1);
    assert_ne!(original, edited);
    std::fs::write(&file, edited).unwrap();
    let current = load();
    let next = laws(&current, ToolKind::Z3);
    let tool = provisioned(&project, ToolKind::Z3);
    let (failed, now) = check_with_snapshot(&current, &next, &policy, &tool, &request(0)).unwrap();
    assert!(!failed.accepted);
    let delta = now
        .changes_from(&before, before.id(), now.id(), 0, 1, 4096)
        .unwrap();
    let page: Value = serde_json::from_str(&delta).unwrap();
    assert_eq!(
        page["changes"][0]["current"]["attempt"],
        "disproved_concrete"
    );
    assert!(!delta.contains("counterexample"));
    assert!(before
        .expand(&current, &next, before.id(), law, 4096)
        .is_err());
    let detail: Value =
        serde_json::from_str(&now.expand(&current, &next, now.id(), law, 4096).unwrap()).unwrap();
    assert_eq!(detail["goal"]["guards"], json!(["a >= 0", "a <= 100"]));
    assert_eq!(detail["witness_values"], "redacted");
}

#[test]
#[ignore = "explicit installed Z3, exact restart and opt-in diagnostic model"]
fn strict_delta_resume_and_witness_pages() {
    use semaprax::assurance_manifest::law_set::installed_workflow::{
        held::HeldCheck, Request, SourceGoal, View,
    };
    let project = fresh_project("held-pages", false);
    let params = (0..12).map(|i| format!(", p{i}: i64")).collect::<String>();
    let guards = (0..12)
        .map(|i| format!(" requires p{i} == {i}\n"))
        .collect::<String>();
    let args = (0..12).map(|i| format!(", {i}")).collect::<String>();
    let source = format!(
        r#"module app.fresh;
@id("fresh.seventeen")
fn seventeen(a: i64{params}) -> i64
 requires a == 0
 {guards}
 ensures result == a + 17
{{ a + 16 }}
@id("fresh.main")
fn main() -> i64 {{ seventeen(0{args}) }}
"#
    );
    let path = "src/app.spx";
    project.write_source(path, &source);
    let rev = project.revision();
    let set = laws(&rev, ToolKind::Z3);
    let law = "fresh.law.seventeen";
    let tool = || provisioned(&project, ToolKind::Z3);
    let policy = StrictLawPolicy::new(
        set.clone(),
        BTreeMap::from([(law.into(), requirement(&tool()))]),
    )
    .unwrap();
    let capture = |show, resume: Option<&str>| {
        let r = project.revision();
        let s = laws(&r, ToolKind::Z3);
        HeldCheck::capture(
            &r,
            &s,
            &policy,
            &tool(),
            &Request {
                law_id: law,
                source_goal: Some(SourceGoal {
                    path,
                    declaration: "fresh.seventeen",
                    ensures_index: 0,
                }),
                view: View::Detail,
                max_bytes: 65536,
                show_witness_values: show,
                expected_candidate_revision: Some(r.project_revision()),
            },
            resume,
        )
    };
    let hidden = capture(false, None).unwrap();
    let doc: Value = serde_json::from_str(&hidden.receipt(&rev, &set, 65536).unwrap()).unwrap();
    assert!(doc.get("witness").is_none());
    assert_eq!(doc["witness_values"], "redacted");
    assert!(hidden
        .witness_page(hidden.snapshot().id(), law, "", 0, 1, 4096)
        .is_err());
    let shown = capture(true, Some(hidden.checkpoint())).unwrap();
    let receipt: Value = serde_json::from_str(&shown.receipt(&rev, &set, 65536).unwrap()).unwrap();
    assert_eq!(receipt["row"]["attempt"], "disproved_concrete");
    assert_eq!(receipt["witness"]["count"], 13);
    let token = receipt["witness"]["token"].as_str().unwrap();
    let id = shown.snapshot().id();
    assert!(shown.witness_page(id, "other", token, 0, 1, 4096).is_err());
    assert!(shown.witness_page(id, law, "wrong", 0, 1, 4096).is_err());
    assert!(shown.witness_page("stale", law, token, 0, 1, 4096).is_err());
    for (offset, limit, bytes) in [
        (0, 0, 4096),
        (0, 65, 4096),
        (13, 1, 4096),
        (0, 13, 256),
        (0, 1, 65537),
    ] {
        assert!(shown
            .witness_page(id, law, token, offset, limit, bytes)
            .is_err());
    }
    let mut offset = 0;
    let mut values = BTreeMap::new();
    loop {
        let page: Value =
            serde_json::from_str(&shown.witness_page(id, law, token, offset, 5, 4096).unwrap())
                .unwrap();
        let rows = page["rows"].as_array().unwrap();
        assert_eq!(page["omitted"], 13 - rows.len());
        for row in rows {
            assert!(values
                .insert(row[0].as_str().unwrap().to_string(), row[1].clone())
                .is_none());
        }
        let Some(next) = page["next_offset"].as_u64() else {
            break;
        };
        assert_eq!(next as usize, offset + rows.len());
        offset = next as usize;
    }
    assert_eq!(values.len(), 13);
    assert_eq!(values["a"]["value"], "0");
    for i in 0..12 {
        assert_eq!(values[&format!("p{i}")]["value"], json!(i.to_string()));
    }
    project.write_source(path, &source.replace("a + 16", "a + 17"));
    assert!(capture(false, Some(hidden.checkpoint())).is_err());
    let repaired = capture(false, None).unwrap();
    let resumed = capture(false, Some(repaired.checkpoint())).unwrap();
    let r = project.revision();
    let s = laws(&r, ToolKind::Z3);
    let ok: Value = serde_json::from_str(&resumed.receipt(&r, &s, 65536).unwrap()).unwrap();
    assert_eq!(ok["accepted"], true);
    assert_eq!(ok["row"]["attempt"], "proved");
}
