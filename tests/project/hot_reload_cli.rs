use crate::calculator_project::calculator;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

fn start_child(root: &Path) -> std::process::Child {
    start_mode(root, "--jsonl")
}

fn start_mode(root: &Path, mode: &str) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("dev")
        .arg(root.join("semaprax.toml"))
        .arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn request(id: u64, op: &str) -> String {
    format!("{{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":{id},\"op\":\"{op}\"}}\n")
}

fn send(input: &mut impl Write, id: u64, op: &str) {
    input.write_all(request(id, op).as_bytes()).unwrap();
    input.flush().unwrap();
}

fn receive(output: &mut impl BufRead) -> Value {
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert!(line.len() <= 8192, "response exceeds the control bound");
    serde_json::from_str(&line).unwrap()
}

fn rewrite(path: &std::path::Path, old: &str, new: &str) {
    let source = fs::read_to_string(path).unwrap();
    assert!(source.contains(old), "fixture source is unexpectedly stale");
    fs::write(path, source.replacen(old, new, 1)).unwrap();
}

#[test]
fn dev_jsonl_child_handles_split_coalesced_eof_stop_and_bounded_output() {
    let fixture = calculator("hot-reload-cli");
    let mut child = start_child(&fixture);
    let mut stdin = child.stdin.take().unwrap();
    let start = request(1, "start");
    stdin.write_all(&start.as_bytes()[..11]).unwrap();
    stdin.flush().unwrap();
    stdin.write_all(&start.as_bytes()[11..]).unwrap();
    let mut input = request(2, "status");
    input.push_str(&request(2, "status"));
    input.push_str(&request(3, "invoke"));
    input.push_str(&request(4, "stop"));
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let rows = BufReader::new(output.stdout.as_slice())
        .lines()
        .map(|line| {
            let line = line.unwrap();
            assert!(line.len() <= 8192);
            serde_json::from_str::<Value>(&line).unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter()
            .map(|row| row["event"].as_str())
            .collect::<Vec<_>>(),
        vec![
            Some("started"),
            Some("status"),
            Some("rejected"),
            Some("invoked"),
            Some("stopped")
        ]
    );
    assert_eq!(rows[2]["message"], "request id is stale");
    assert_eq!(rows[3]["invocation"]["outcome"]["kind"], "returned");

    let mut eof = start_child(&fixture);
    eof.stdin
        .take()
        .unwrap()
        .write_all(request(1, "start").as_bytes())
        .unwrap();
    let eof_output = eof.wait_with_output().unwrap();
    assert!(eof_output.status.success());
    assert_eq!(
        String::from_utf8(eof_output.stdout)
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn dev_jsonl_child_rejects_malformed_and_oversized_frames() {
    let fixture = calculator("hot-reload-cli");
    let mut child = start_child(&fixture);
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"{bad}\n").unwrap();
    stdin.write_all(&vec![b'x'; 4097]).unwrap();
    stdin.write_all(b"\n").unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(!output.stderr.is_empty());
    let rows = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows[0]["event"], "rejected");
    assert_eq!(rows[1]["message"], "control frame exceeds its bound");
}

#[test]
fn dev_jsonl_child_keeps_b_active_when_invalid_c_is_rejected() {
    let fixture = calculator("hot-reload-cli");
    let mut child = start_child(&fixture);
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());

    send(&mut input, 1, "start");
    let a = receive(&mut output);
    assert_eq!(a["event"], "started");
    assert_eq!(a["generation"], 0);

    rewrite(
        &fixture.join("src/app.spx"),
        "multiply(6, 7)",
        "multiply(6, 8)",
    );
    send(&mut input, 2, "plan");
    let b_plan = receive(&mut output);
    assert_eq!(b_plan["event"], "candidate_admitted");
    assert_eq!(b_plan["plan"]["decision"], "eligible_code_replacement");

    send(&mut input, 3, "activate");
    let b = receive(&mut output);
    assert_eq!(b["event"], "activated");
    assert_eq!(b["generation"], 1);

    rewrite(&fixture.join("src/app.spx"), "multiply(6, 8)", "multiply(");
    send(&mut input, 4, "plan");
    let invalid_c = receive(&mut output);
    assert_eq!(invalid_c["event"], "candidate_rejected");
    assert_eq!(invalid_c["generation"], 1);

    send(&mut input, 5, "invoke");
    let b_after_c = receive(&mut output);
    assert_eq!(b_after_c["event"], "invoked");
    assert_eq!(b_after_c["generation"], 1);
    assert_eq!(
        b_after_c["invocation"]["outcome"],
        serde_json::json!({"kind":"returned","value":48})
    );

    send(&mut input, 6, "stop");
    assert_eq!(receive(&mut output)["event"], "stopped");
    drop(input);
    let status = child.wait().unwrap();
    assert!(status.success());
}

#[test]
fn dev_jsonl_child_discards_a_pending_candidate_when_source_returns_to_the_active_revision() {
    let fixture = calculator("hot-reload-cli");
    let app = fixture.join("src/app.spx");
    let original = fs::read(&app).unwrap();
    let mut child = start_child(&fixture);
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());

    send(&mut input, 1, "start");
    let a = receive(&mut output);
    assert_eq!(a["event"], "started");

    rewrite(&app, "multiply(6, 7)", "multiply(6, 8)");
    send(&mut input, 2, "plan");
    let b = receive(&mut output);
    assert_eq!(b["event"], "candidate_admitted");
    assert_ne!(
        b["plan"]["candidate_project_revision"],
        a["active_project_revision"]
    );

    // Exact A bytes again: unchanged, and no stale plan for B is offered.
    fs::write(&app, &original).unwrap();
    send(&mut input, 3, "plan");
    let reverted = receive(&mut output);
    assert_eq!(reverted["event"], "unchanged");
    assert!(reverted.get("plan").is_none(), "{reverted}");
    assert_eq!(
        reverted["active_project_revision"],
        a["active_project_revision"]
    );

    send(&mut input, 4, "activate");
    let refused = receive(&mut output);
    assert_eq!(refused["event"], "rejected");
    assert_eq!(refused["message"], "no retained activation plan");

    // A subsequent valid change still plans and activates normally.
    rewrite(&app, "multiply(6, 7)", "multiply(6, 9)");
    send(&mut input, 5, "plan");
    assert_eq!(receive(&mut output)["event"], "candidate_admitted");
    send(&mut input, 6, "activate");
    let activated = receive(&mut output);
    assert_eq!(activated["event"], "activated");
    assert_eq!(activated["generation"], 1);

    send(&mut input, 7, "stop");
    assert_eq!(receive(&mut output)["event"], "stopped");
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn runtime_status_dev_invocation_agrees_across_renderers_and_remains_usable() {
    fn invoke(root: &Path, mode: &str) -> Vec<String> {
        let mut child = start_mode(root, mode);
        let mut input = child.stdin.take().unwrap();
        send(&mut input, 1, "start");
        send(&mut input, 2, "invoke");
        send(&mut input, 3, "status");
        send(&mut input, 4, "stop");
        drop(input);
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(!stdout.contains("NormalizedStatus"));
        assert!(stdout.lines().all(|line| line.len() < 8192));
        let lines: Vec<_> = stdout.lines().map(str::to_owned).collect();
        assert_eq!(lines.len(), 4);
        lines
    }
    let fixture = calculator("dev-runtime-status");
    let success = invoke(&fixture, "--human");
    assert!(
        success[1].contains("returned 42, steps used "),
        "{success:?}"
    );
    let app = fixture.join("src/app.spx");
    rewrite(&app, "multiply(6, 7)", "multiply(6, 7) / subtract(1, 1)");
    let rows = invoke(&fixture, "--jsonl");
    let json: Vec<Value> = rows
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(json[0]["event"], "started");
    assert_eq!(json[1]["event"], "invoked");
    assert_eq!(
        json[1]["invocation"]["outcome"],
        serde_json::json!({
            "kind": "language_failure",
            "status": {
                "schema": "semaprax.status.v1",
                "domain_id": "semaprax.arithmetic.v1",
                "code": 4,
                "class": "arithmetic",
                "retryable": false
            }
        })
    );
    let steps = json[1]["invocation"]["steps_used"].as_u64().unwrap();
    assert!(steps > 0);
    assert_eq!(json[2]["event"], "status");
    assert_eq!(json[2]["generation"], 0);
    assert_eq!(
        json[2]["active_project_revision"],
        json[0]["active_project_revision"]
    );
    assert_eq!(json[3]["event"], "stopped");
    let human = invoke(&fixture, "--human");
    assert!(
        human[1].ends_with(&format!(
            "language failure semaprax.arithmetic.v1/4 (division by zero), steps used {steps}"
        )),
        "{human:?}"
    );
    assert!(human[2].contains("SEMAPRAX dev status"));
}

#[test]
fn dev_depth_denial_follows_the_active_import_across_recovery() {
    use semaprax::project::{
        prepare_project_interpreter, verify_project_source_trace_against_revision,
        with_authenticated_project, PreparedProjectExecutionOptions,
        PreparedProjectInterpreterOptions, ProjectExecutionCancellation,
    };

    let fixture = calculator("dev-depth");
    let core = fixture.join("src/core.spx");
    let app = fixture.join("src/app.spx");
    // Both imported calls are arguments to add. Each recursive step also
    // leaves a pending addition, so no tail transfer can elide the denial.
    rewrite(
        &core,
        "left * right",
        "if right == 9 { 1 + multiply(left, right) } else { left * right }",
    );
    rewrite(
        &core,
        "left - right",
        "if right == 9 { 1 + subtract(left, right) } else { left - right }",
    );
    rewrite(&app, "multiply(6, 7)", "multiply(6, 9)");
    let source = fs::read_to_string(&core).unwrap();
    let site = |name: &str| {
        let line = source
            .lines()
            .position(|line| line.starts_with(&format!("fn {name}(")))
            .unwrap()
            + 1;
        format!(r#"refused call to fn {name} @id("calculator.{name}") at src/core.spx:{line}:1"#)
    };

    with_authenticated_project(&fixture.join("semaprax.toml"), |snapshot| {
        let revision = snapshot.retain_revision();
        let prepared = prepare_project_interpreter(
            revision.clone(),
            PreparedProjectInterpreterOptions::default(),
        )?;
        let options = PreparedProjectExecutionOptions {
            max_trace_events: 1,
            ..PreparedProjectExecutionOptions::default()
        };
        let cancellation = ProjectExecutionCancellation::new();
        let traced = prepared.execute_entry(&options, &cancellation)?;
        assert!(traced.trace().truncated());
        assert_eq!(traced.trace().recorded_events(), 1);
        assert_eq!(traced.depth_site().unwrap().trim_start(), site("multiply"));
        assert!(!traced.trace().envelope().contains("refused call"));
        verify_project_source_trace_against_revision(&revision, traced.trace().envelope())
            .map_err(|error| vec![error])?;
        cancellation.cancel();
        let cancelled = prepared.execute_entry(&options, &cancellation)?;
        assert!(cancelled.depth_site().is_none());
        Ok(())
    })
    .unwrap();

    let mut json = start_child(&fixture);
    let mut input = json.stdin.take().unwrap();
    let mut output = BufReader::new(json.stdout.take().unwrap());
    send(&mut input, 1, "start");
    assert_eq!(receive(&mut output)["event"], "started");
    send(&mut input, 2, "invoke");
    let row = receive(&mut output);
    let steps = row["invocation"]["steps_used"].as_u64().unwrap();
    assert!(steps > 0);
    assert_eq!(
        row["invocation"],
        serde_json::json!({"outcome": {"kind":"call_depth_exceeded"}, "steps_used":steps})
    );
    assert!(!row.to_string().contains("refused call"));
    send(&mut input, 3, "stop");
    assert_eq!(receive(&mut output)["event"], "stopped");
    drop(input);
    assert!(json.wait().unwrap().success());

    let mut child = start_mode(&fixture, "--human");
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut exchange = |id, op: &str, event: &str, generation: usize| {
        send(&mut input, id, op);
        let mut text = String::new();
        output.read_line(&mut text).unwrap();
        assert!(text.len() <= 8192 && text.ends_with('\n'));
        assert!(
            text.starts_with(&format!(
                "SEMAPRAX dev {event}: generation {generation}; active "
            )),
            "{text}"
        );
        text
    };
    exchange(1, "start", "started", 0);
    // Disk changes before a plan cannot alter the active source location.
    fs::write(&core, "invalid").unwrap();
    let first = exchange(2, "invoke", "invoked", 0);
    assert!(
        first.ends_with(&format!(
            "call-depth bound exceeded, {}, steps used {steps}\n",
            site("multiply")
        )),
        "{first}"
    );
    fs::write(&core, &source).unwrap();
    rewrite(&app, "multiply(6, 9)", "multiply(6, 7)");
    exchange(3, "plan", "candidate_admitted", 0);
    exchange(4, "activate", "activated", 1);
    let recovered = exchange(5, "invoke", "invoked", 1);
    assert!(
        recovered.contains("returned 42, steps used "),
        "{recovered}"
    );
    assert!(!recovered.contains("refused call"));
    rewrite(
        &app,
        "subtract(divide(4, 2), 2)",
        "subtract(divide(4, 2), 9)",
    );
    exchange(6, "plan", "candidate_admitted", 1);
    exchange(7, "activate", "activated", 2);
    let next = exchange(8, "invoke", "invoked", 2);
    assert!(
        next.contains(&format!(
            "call-depth bound exceeded, {}, steps used ",
            site("subtract")
        )),
        "{next}"
    );
    assert!(!next.contains("multiply"));
    send(&mut input, 9, "stop");
    drop(input);
    let mut stopped = String::new();
    output.read_line(&mut stopped).unwrap();
    assert!(stopped.starts_with("SEMAPRAX dev stopped:"));
    assert!(child.wait().unwrap().success());
}
