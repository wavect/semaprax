//! `run --caps --policy` with `--record` and `--replay`. The program copies its
//! stdin and then the file that its first argument names to stdout.
#![cfg(unix)]

use crate::{piped_command, temp_dir::TempDir};
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};

const COPY: &str = r#"
module test.policy_replay;
permit { fs.read, process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.emit")
fn emit(data: borrow Slice<u8>) -> bool uses { process.stdout.write } {
    let view = byte_range(data, 0usize, byte_len(data));
    stdout_append(view) == byte_len(view)
}
@id("line.run")
fn run() -> bool uses { fs.read, process.args.read, process.stdin.read, process.stdout.write } {
    let input = stdin_read();
    let first = emit(bytes_as_slice(input));
    let name = arg_utf8(0usize);
    let path = str_as_bytes(name);
    let owned = file_read(path, byte_len(path), 64usize);
    first && emit(bytes_as_slice(owned))
}
@id("main") fn main() -> i64 { 0 }
"#;
const CAPS: &str = "process.args.read,process.stdin.read,process.stdout.write,fs.read";

fn workspace() -> TempDir {
    let dir = TempDir::new("policy-replay");
    std::fs::create_dir(dir.join("data")).unwrap();
    std::fs::write(dir.join("app.spx"), COPY).unwrap();
    std::fs::write(dir.join("data/a.txt"), "alpha").unwrap();
    write_policy(&dir, 4);
    dir
}

fn write_policy(dir: &Path, max_reads: usize) {
    let policy = json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
        "files":{"directories":["data"],"max_reads":max_reads,"max_bytes":64}});
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
}

fn run(dir: &Path, extra: &[&str], input: &[u8]) -> Output {
    run_with(dir, CAPS, extra, input)
}

fn run_with(dir: &Path, caps: &str, extra: &[&str], input: &[u8]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command
        .current_dir(dir)
        .args(["run", "app.spx", "--caps", caps, "--policy", "policy.json"])
        .args(extra);
    piped_command::run(&mut command, input).0
}

fn refused(output: &Output, message: &str) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(message), "{stderr}");
}

#[test]
fn command_policy_replay_needs_no_host_and_repeats_the_run() {
    use std::os::unix::fs::PermissionsExt;
    let dir = workspace();
    let live = run(&dir, &["--record", "run.json", "--", "data/a.txt"], b"in:");
    assert_eq!(live.status.code(), Some(0), "{live:?}");
    assert_eq!(live.stdout, b"in:alpha");
    let file = dir.join("run.json");
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let text = std::fs::read_to_string(&file).unwrap();
    let recording: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(recording["schema"], "semaprax.command-recording.v1");
    assert_eq!(recording["arguments"], json!(["data/a.txt"]));
    assert_eq!(recording["stdin"], "696e3a");
    assert_eq!(recording["result"]["outcome"], "true");
    assert_eq!(recording["result"]["used"]["files"], 1);
    assert_eq!(
        recording["calls"],
        json!([
            {"stdin_read":{}},
            {"stdout_write":{"bytes":"696e3a"}},
            {"arg_utf8":{"index":0}},
            {"file_read":{"path":"646174612f612e747874","max":64,"result":{"bytes":"616c706861"}}},
            {"stdout_write":{"bytes":"616c706861"}}
        ])
    );
    // Recording again produces the same bytes, but never over an old file.
    refused(
        &run(&dir, &["--record", "run.json", "--", "data/a.txt"], b"x"),
        "as a new file",
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    run(&dir, &["--record", "two.json", "--", "data/a.txt"], b"in:");
    assert_eq!(std::fs::read_to_string(dir.join("two.json")).unwrap(), text);
    std::os::unix::fs::symlink("dangling", dir.join("link.json")).unwrap();
    refused(
        &run(&dir, &["--record", "link.json", "--", "data/a.txt"], b"x"),
        "as a new file",
    );
    assert!(!dir.join("dangling").exists());

    // Neither the directory nor other stdin reaches a replay.
    std::fs::remove_dir_all(dir.join("data")).unwrap();
    let replayed = run(&dir, &["--replay", "run.json"], b"other");
    assert_eq!(replayed.status.code(), Some(0), "{replayed:?}");
    assert_eq!(replayed.stdout, live.stdout);
    let json = run(&dir, &["--replay", "run.json", "--json"], b"");
    let receipt: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(receipt["outcome"], "true");
    assert_eq!(
        receipt["replay"],
        json!({"calls":5,"source_changed":false,"difference":null})
    );
}

#[test]
fn command_policy_replay_stops_at_the_first_different_call() {
    let dir = workspace();
    run(&dir, &["--record", "run.json", "--", "data/a.txt"], b"in:");
    std::fs::remove_dir_all(dir.join("data")).unwrap();
    let difference = |source: &str| {
        std::fs::write(dir.join("app.spx"), source).unwrap();
        let plain = run(&dir, &["--replay", "run.json"], b"");
        refused(&plain, "command replay differs at call");
        let out = run(&dir, &["--replay", "run.json", "--json"], b"");
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(receipt["outcome"], "replay_differs");
        assert_eq!(receipt["stdout_bytes"], 0);
        assert_eq!(receipt["replay"]["source_changed"], true);
        receipt["replay"]["difference"].clone()
    };
    // A renamed local changes no call.
    std::fs::write(dir.join("app.spx"), COPY.replace("owned", "content")).unwrap();
    assert!(run(&dir, &["--replay", "run.json"], b"").status.success());

    let index = COPY.replace("arg_utf8(0usize)", "arg_utf8(1usize)");
    assert_eq!(
        difference(&index),
        json!({"call":2,"recorded":"arg_utf8","actual":"arg_utf8"})
    );
    let bound = COPY.replace("64usize", "32usize");
    assert_eq!(
        difference(&bound),
        json!({"call":3,"recorded":"file_read","actual":"file_read"})
    );
    let skipped = COPY.replace(
        "let first = emit(bytes_as_slice(input));",
        "let first = true;",
    );
    assert_eq!(
        difference(&skipped),
        json!({"call":1,"recorded":"stdout_write","actual":"arg_utf8"})
    );
    let extra = COPY.replace(
        "first && emit(bytes_as_slice(owned))",
        "first && emit(bytes_as_slice(owned)) && args_len() == 1usize",
    );
    assert_eq!(
        difference(&extra),
        json!({"call":5,"recorded":null,"actual":"args_len"})
    );
    let early = COPY.replace("first && emit(bytes_as_slice(owned))", "first");
    assert_eq!(
        difference(&early),
        json!({"call":4,"recorded":"stdout_write","actual":null})
    );
    let result = COPY.replace(
        "first && emit(bytes_as_slice(owned))",
        "first && !emit(bytes_as_slice(owned))",
    );
    assert_eq!(
        difference(&result),
        json!({"call":5,"recorded":null,"actual":null})
    );
}

#[test]
fn command_policy_replay_repeats_failures_and_budgets() {
    let dir = workspace();
    for (name, path) in [("missing", "data/none"), ("denied", "app.spx")] {
        let file = format!("{name}.json");
        let live = run(&dir, &["--record", &file, "--json", "--", path], b"in:");
        assert_eq!(live.status.code(), Some(2), "{live:?}");
        let mut again: Value =
            serde_json::from_slice(&run(&dir, &["--replay", &file, "--json"], b"").stdout).unwrap();
        again.as_object_mut().unwrap().remove("replay").unwrap();
        assert_eq!(
            again,
            serde_json::from_slice::<Value>(&live.stdout).unwrap()
        );
    }
    let missing: Value =
        serde_json::from_slice(&std::fs::read(dir.join("missing.json")).unwrap()).unwrap();
    assert_eq!(
        missing["calls"][3]["file_read"]["result"],
        json!({"status":2})
    );
    // A refused read is no effect: only the result mentions it.
    let denied: Value =
        serde_json::from_slice(&std::fs::read(dir.join("denied.json")).unwrap()).unwrap();
    assert_eq!(denied["calls"].as_array().unwrap().len(), 3);
    assert_eq!(denied["result"]["failure"]["kind"], "scope");
    // The recorded budgets belong to the recording.
    write_policy(&dir, 3);
    refused(
        &run(&dir, &["--replay", "missing.json"], b""),
        "another policy",
    );
}

#[test]
fn command_policy_replay_options_and_files_are_checked() {
    let dir = workspace();
    run(&dir, &["--record", "run.json", "--", "data/a.txt"], b"in:");
    for flags in [
        &["--record", "x.json", "--replay", "run.json"][..],
        &["--record", "x.json", "--policy-preview"],
        &["--record", "x.json", "--native"],
        &["--record", "x.json", "--wasm"],
        &["--replay", "run.json", "--native"],
        &["--replay", "run.json", "--wasm"],
        &["--replay", "run.json", "--policy-preview"],
        &["--replay", "run.json", "--max-steps", "9"],
        &["--replay", "run.json", "--", "data/a.txt"],
        &["--replay", "run.json", "--replay", "run.json"],
        &["--replay", "none.json"],
        &["--replay", "data"],
    ] {
        let out = run(&dir, flags, b"");
        assert_eq!(out.status.code(), Some(2), "{flags:?} {out:?}");
        assert!(out.stdout.is_empty(), "{flags:?} {out:?}");
    }
    let caps =
        "process.args.read,process.stdin.read,process.stdout.write,process.stderr.write,fs.read";
    refused(
        &run_with(&dir, caps, &["--replay", "run.json"], b""),
        "another policy or grant",
    );
    // Admission that fails after the file was created leaves none behind.
    let out = run(
        &dir,
        &["--record", "x.json", "--", "data/a.txt"],
        &[0; 65537],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(!dir.join("x.json").exists());

    let text = std::fs::read_to_string(dir.join("run.json")).unwrap();
    for (from, to) in [
        ("command-recording.v1", "command-recording.v2"),
        ("\"schema\"", "\"extra\":1,\"schema\""),
        ("696e3a", "696E3A"),
        ("696e3a", "696"),
        ("\"max\":64", "\"max\":4"),
        ("\"max\":64", "\"max\":1048577"),
        ("{\"bytes\":\"616c706861\"}}", "{\"status\":1}}"),
        ("646174612f612e747874", "2e2e2f612e747874"),
        ("\"stdin_read\"", "\"network_read\""),
    ] {
        assert!(text.contains(from), "{from}");
        std::fs::write(dir.join("bad.json"), text.replacen(from, to, 1)).unwrap();
        refused(
            &run(&dir, &["--replay", "bad.json"], b""),
            "invalid recording",
        );
    }
    // Above the former 64 KiB limit the call is valid, but differs
    // from the recorded program's request. The 1 MiB boundary is inclusive.
    for max in [65537, 1048576] {
        let changed = text.replacen("\"max\":64", &format!("\"max\":{max}"), 1);
        std::fs::write(dir.join("bad.json"), changed).unwrap();
        refused(
            &run(&dir, &["--replay", "bad.json"], b""),
            "command replay differs at call 3",
        );
    }
    std::fs::write(dir.join("bad.json"), " ".repeat(8 * 1024 * 1024 + 1)).unwrap();
    refused(
        &run(&dir, &["--replay", "bad.json"], b""),
        "exceeds its bound",
    );
}

fn print_case(dir: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(dir)
        .args(["test", "app.spx", "--from-recording", "run.json"])
        .args(extra)
        .output()
        .unwrap()
}

#[test]
fn a_recording_becomes_a_test_on_declared_inputs() {
    let dir = workspace();
    run(&dir, &["--record", "run.json", "--", "data/a.txt"], b"in:");
    std::fs::remove_dir_all(dir.join("data")).unwrap();
    let out = print_case(&dir, &[]);
    assert!(out.status.success(), "{out:?}");
    let case = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        case,
        r#"@id("line.test_recorded")
@given_args("data/a.txt")
@given_stdin("in:")
@given_file("data/a.txt", "alpha")
@expect_stdout("in:alpha")
fn test_recorded() -> i64
    uses { fs.read, process.args.read, process.stdin.read, process.stdout.write }
{
    if run() { 0 } else { 1 }
}
"#
    );
    // The printed text is a passing and canonical part of the file.
    let whole = format!("{COPY}\n{case}");
    let program = semaprax::check(&whole, "app.spx").unwrap();
    assert!(semaprax::format::canonical(&program).contains(&case));
    std::fs::write(dir.join("app.spx"), &whole).unwrap();
    let mut test = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    test.current_dir(&dir).args(["test", "app.spx"]);
    assert!(test.output().unwrap().status.success());

    // The name is taken now; another one is not.
    let refusal = |out: Output, message: &str| {
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(message), "{stderr}");
    };
    refusal(print_case(&dir, &[]), "already has a function");
    let named = print_case(&dir, &["--name", "test_copy"]);
    assert!(named.status.success(), "{named:?}");
    refusal(
        print_case(&dir, &["--name", "copy"]),
        "`copy` is not `test_`",
    );

    // A program that changed since does not repeat the run.
    std::fs::write(
        dir.join("app.spx"),
        COPY.replace("first && emit(bytes_as_slice(owned))", "first"),
    )
    .unwrap();
    refusal(print_case(&dir, &[]), "does not repeat the recorded run");
}

fn record_clock(ms: i64) -> (TempDir, String, Value) {
    let dir = TempDir::new("recorded-clock");
    let source = format!(
        r#"module test.policy_clock;
permit {{ clock.read }}
@id("line.run")
fn run() -> bool uses {{ clock.read }} {{
    let first = clock_read();
    first == clock_read() && first == {ms}
}}
@id("main") fn main() -> i64 {{ 0 }}
"#
    );
    let policy =
        json!({"schema":"semaprax.command-policy.v1","entry":"line.run","clock":{"fixed_ms":ms}});
    std::fs::write(dir.join("app.spx"), &source).unwrap();
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let live = run_with(&dir, "clock.read", &["--record", "run.json"], b"");
    assert_eq!(live.status.code(), Some(0), "{live:?}");
    let recording: Value =
        serde_json::from_slice(&std::fs::read(dir.join("run.json")).unwrap()).unwrap();
    assert_eq!(
        recording["calls"],
        json!([{"clock_read":{"ms":ms}},{"clock_read":{"ms":ms}}])
    );
    std::fs::remove_file(dir.join("policy.json")).unwrap();
    (dir, source, recording)
}

#[test]
fn recorded_clock_converts_equal_reads_to_one_canonical_offline_test() {
    for ms in [0, 253_402_300_799_999_i64] {
        let (dir, source, _) = record_clock(ms);
        let output = print_case(&dir, &[]);
        assert!(output.status.success(), "{output:?}");
        let case = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            case,
            format!(
                r#"@id("line.test_recorded")
@given_clock("{ms}")
fn test_recorded() -> i64
    uses {{ clock.read }}
{{
    if run() {{ 0 }} else {{ 1 }}
}}
"#
            )
        );
        let path = dir.join("app.spx");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        let whole = format!("{source}\n{case}");
        let program = semaprax::check(&whole, &path).unwrap();
        assert!(semaprax::format::canonical(&program).contains(&case));
        std::fs::write(&path, whole).unwrap();
        std::fs::remove_file(dir.join("run.json")).unwrap();
        let tested = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&dir)
            .args(["test", "app.spx", "--json"])
            .output()
            .unwrap();
        assert!(tested.status.success(), "{tested:?}");
        let report: Value = serde_json::from_slice(&tested.stdout).unwrap();
        assert_eq!(report["tests"][0]["stable_id"], "line.test_recorded");
        assert_eq!(report["tests"][0]["passed"], true, "{report}");
    }
}

#[test]
fn recorded_clock_refuses_invalid_witnesses_and_changed_results_without_a_case() {
    let (dir, source, recording) = record_clock(123);
    let reject = |edited: &Value, status: i32, reason: &str| {
        std::fs::write(dir.join("run.json"), edited.to_string()).unwrap();
        let output = print_case(&dir, &[]);
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains(reason), "{text}");
    };
    let mut missing = recording.clone();
    missing["calls"] = json!([]);
    reject(&missing, 1, "no recorded time");
    for count in [1, 3] {
        let mut wrong_count = recording.clone();
        wrong_count["calls"] = Value::Array(vec![recording["calls"][0].clone(); count]);
        reject(&wrong_count, 1, "clock read count");
    }
    let mut ungranted = recording.clone();
    for grants in [
        json!([]),
        json!(["clock.read", "clock.read"]),
        json!(["clock.read", "fs.read"]),
        json!(["unknown", "clock.read"]),
    ] {
        ungranted["granted"] = grants;
        reject(&ungranted, 1, "recording lacks a clock.read grant");
    }
    let mut conflict = recording.clone();
    conflict["calls"][1]["clock_read"]["ms"] = json!(124);
    reject(&conflict, 1, "recorded clock reads disagree");
    for ms in [-1, 253_402_300_800_000_i64] {
        let mut outside = recording.clone();
        outside["calls"] = json!([{"clock_read":{"ms":ms}},{"clock_read":{"ms":ms}}]);
        reject(&outside, 1, "must be between 0 and");
    }
    for answer in [
        json!({}),
        json!({"ms":"123"}),
        json!({"ms":123, "extra":0}),
        json!([123]),
    ] {
        let mut invalid = recording.clone();
        invalid["calls"][1]["clock_read"] = answer;
        reject(&invalid, 2, "invalid recording");
    }
    std::fs::write(
        dir.join("app.spx"),
        source.replace("first == 123", "first == 124"),
    )
    .unwrap();
    reject(&recording, 1, "does not repeat the recorded run");
    let no_clock = r#"module test.policy_clock;
@id("line.run") fn run() -> bool { true }
@id("main") fn main() -> i64 { 0 }
"#;
    std::fs::write(dir.join("app.spx"), no_clock).unwrap();
    reject(&recording, 1, "entry does not use");
}

#[test]
fn a_recording_beyond_the_attributes_gives_no_test() {
    for (contents, argument, message) in [
        (&b"alpha"[..], "data/none.txt", "did not return"),
        (&b"\xff"[..], "data/a.txt", "is not UTF-8"),
    ] {
        let dir = workspace();
        std::fs::write(dir.join("data/a.txt"), contents).unwrap();
        run(&dir, &["--record", "run.json", "--", argument], b"in:");
        let out = print_case(&dir, &[]);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(message), "{stderr}");
    }
}

fn denied_replay(dir: &Path, mode: &str, file: &str) -> Value {
    let output = run(dir, &[mode, file, "--json"], b"");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let receipt: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["stdout_bytes"], 0);
    assert_eq!(receipt["stderr_bytes"], 0);
    receipt
}

#[test]
fn command_policy_replay_denials_distinguishes_file_operations_without_host_access() {
    let dir = workspace();
    for (mode, file) in [("--record", "v1"), ("--record-denials", "v2")] {
        let out = run(&dir, &[mode, file, "--", "app.spx"], b"in:");
        refused(&out, "denied fs.read");
    }
    let read = |file: &str| -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(file)).unwrap()).unwrap()
    };
    let mut strict = read("v2");
    assert_eq!(strict["schema"], "semaprax.command-recording.v2");
    assert_eq!(
        strict.as_object_mut().unwrap().remove("terminal").unwrap(),
        json!({"kind":"denied","call":3,"operation":"file_read"})
    );
    strict["schema"] = json!("semaprax.command-recording.v1");
    assert_eq!(strict, read("v1"));
    std::fs::remove_dir_all(dir.join("data")).unwrap();
    let same = denied_replay(&dir, "--replay-denials", "v2");
    assert_eq!(same["outcome"], "budget_denied");
    assert_eq!(same["failure"]["kind"], "scope");
    assert_eq!(
        same["replay"],
        json!({"source_changed":false,"calls":3,"difference":null})
    );

    let changed = COPY
        .replace(
            "let path = str_as_bytes(name);\n    let owned = file_read(path, byte_len(path), 64usize);",
            "let owned = file_read_text(name);",
        )
        .replace(
            "emit(bytes_as_slice(owned))",
            "emit(str_as_bytes(string_as_str(owned)))",
        );
    std::fs::write(dir.join("app.spx"), changed).unwrap();
    let old = denied_replay(&dir, "--replay", "v1");
    assert_eq!(old["outcome"], "budget_denied");
    assert_eq!(old["replay"]["difference"], Value::Null);
    let new = denied_replay(&dir, "--replay-denials", "v2");
    assert_eq!(new["outcome"], "replay_differs");
    assert_eq!(
        new["replay"]["difference"],
        json!({"call":3,"recorded":"file_read","actual":"file_read_text"})
    );
    let plain = run(&dir, &["--replay-denials", "v2"], b"");
    refused(&plain, "command replay differs at call 3");
    assert!(!String::from_utf8_lossy(&plain.stderr).contains("app.spx"));
}

#[test]
fn command_policy_replay_denials_requires_the_version_and_a_closed_witness() {
    let dir = workspace();
    for (mode, file) in [("--record", "v1"), ("--record-denials", "v2")] {
        let out = run(&dir, &[mode, file, "--", "app.spx"], b"in:");
        refused(&out, "denied fs.read");
    }
    for flags in [["--replay", "v2"], ["--replay-denials", "v1"]] {
        refused(&run(&dir, &flags, b""), "invalid recording");
    }
    let mut record: Value =
        serde_json::from_slice(&std::fs::read(dir.join("v2")).unwrap()).unwrap();
    record.as_object_mut().unwrap().remove("terminal");
    for terminal in [
        None,
        Some(Value::Null),
        Some(json!({"kind":"none"})),
        Some(json!({"kind":"denied","operation":"file_read","call":2})),
        Some(json!({"kind":"denied","operation":"args_len","call":3})),
        Some(json!({"kind":"denied","operation":"unrecognized","call":3})),
        Some(json!({"kind":"denied","operation":"file_read","call":3,"path":"private"})),
    ] {
        if let Some(value) = terminal {
            record["terminal"] = value;
        }
        std::fs::write(dir.join("bad"), record.to_string()).unwrap();
        refused(
            &run(&dir, &["--replay-denials", "bad"], b""),
            "invalid recording",
        );
    }
}

#[test]
fn command_policy_replay_denials_uses_the_position_before_a_provider_answer() {
    let dir = workspace();
    let policy = json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
        "files":{"directories":["data"],"max_reads":4,"max_bytes":2}});
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let out = run(
        &dir,
        &["--record-denials", "v2", "--", "data/a.txt"],
        b"in:",
    );
    refused(&out, "denied fs.read");
    let record: Value = serde_json::from_slice(&std::fs::read(dir.join("v2")).unwrap()).unwrap();
    assert_eq!(record["calls"].as_array().unwrap().len(), 4);
    assert_eq!(
        record["terminal"],
        json!({"kind":"denied","call":3,"operation":"file_read"})
    );
    std::fs::remove_dir_all(dir.join("data")).unwrap();
    let same = denied_replay(&dir, "--replay-denials", "v2");
    assert_eq!(same["failure"]["kind"], "maximum_bytes");
    assert_eq!(same["outcome"], "budget_denied");
    assert_eq!(same["replay"]["difference"], Value::Null);
}

#[test]
fn command_policy_replay_denials_names_the_first_refused_charge() {
    let dir = workspace();
    let policy = json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
        "invocation":{"args":{"max":0}},
        "files":{"directories":["data"],"max_reads":4,"max_bytes":64}});
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let out = run(&dir, &["--record-denials", "v2"], b"in:");
    refused(&out, "denied process.args.read");
    let changed = COPY.replace("arg_utf8(0usize)", "arg_utf8(args_len())");
    std::fs::write(dir.join("app.spx"), changed).unwrap();
    let new = denied_replay(&dir, "--replay-denials", "v2");
    assert_eq!(new["outcome"], "replay_differs");
    assert_eq!(
        new["replay"]["difference"],
        json!({"call":2,"recorded":"arg_utf8","actual":"args_len"})
    );
}

#[test]
fn command_policy_replay_denials_requires_explicit_absence_on_success() {
    let dir = workspace();
    let live = run(
        &dir,
        &["--record-denials", "v2", "--", "data/a.txt"],
        b"in:",
    );
    assert!(live.status.success(), "{live:?}");
    let mut record: Value =
        serde_json::from_slice(&std::fs::read(dir.join("v2")).unwrap()).unwrap();
    assert_eq!(record["terminal"], json!({"kind":"none"}));
    std::fs::remove_dir_all(dir.join("data")).unwrap();
    let same = run(&dir, &["--replay-denials", "v2"], b"");
    assert!(same.status.success(), "{same:?}");
    assert_eq!(same.stdout, b"in:alpha");
    record.as_object_mut().unwrap().remove("terminal");
    std::fs::write(dir.join("bad"), record.to_string()).unwrap();
    refused(
        &run(&dir, &["--replay-denials", "bad"], b""),
        "invalid recording",
    );
}

#[test]
fn command_policy_replay_denials_refuses_a_nonterminal_file_status() {
    let dir = workspace();
    let source = COPY.replace(
        "    let input = stdin_read();
    let first = emit(bytes_as_slice(input));
    let name = arg_utf8(0usize);
    let path = str_as_bytes(name);
    let owned = file_read(path, byte_len(path), 64usize);
    first && emit(bytes_as_slice(owned))",
        "    let name = arg_utf8(0usize);
    let code = file_status(name);
    let input = stdin_read();
    code != 0 && emit(bytes_as_slice(input))",
    );
    std::fs::write(dir.join("app.spx"), source).unwrap();
    // The status value lets the command continue. Settlement still withholds
    // both channels, and v1 records the operations following the refusal.
    let old = run(&dir, &["--record", "v1", "--", "app.spx"], b"in:");
    refused(&old, "denied fs.read");
    let record: Value = serde_json::from_slice(&std::fs::read(dir.join("v1")).unwrap()).unwrap();
    assert_eq!(record["result"]["failure"]["kind"], "scope");
    assert_eq!(
        record["calls"],
        json!([
            {"arg_utf8":{"index":0}},
            {"stdin_read":{}},
            {"stdout_write":{"bytes":"696e3a"}}
        ])
    );
    let strict = run(&dir, &["--record-denials", "v2", "--", "app.spx"], b"in:");
    refused(&strict, "terminal denial evidence unavailable");
    assert!(!dir.join("v2").exists());
}

#[test]
fn command_policy_replay_denials_distinguishes_refused_metadata_and_listing() {
    let dir = workspace();
    let stat = COPY.replace(
        "let owned = file_read(path, byte_len(path), 64usize);
    first && emit(bytes_as_slice(owned))",
        "let info = file_stat(path, byte_len(path));
    first && info == 1usize",
    );
    let list = COPY.replace(
        "file_read(path, byte_len(path), 64usize)",
        "file_list(path, byte_len(path), 64usize)",
    );
    for (operation, source) in [("file_stat", &stat), ("file_list", &list)] {
        std::fs::write(dir.join("app.spx"), source).unwrap();
        let out = run(
            &dir,
            &["--record-denials", operation, "--", "data/a.txt"],
            b"in:",
        );
        refused(&out, "denied fs.read");
        let record: Value =
            serde_json::from_slice(&std::fs::read(dir.join(operation)).unwrap()).unwrap();
        assert_eq!(record["result"]["failure"]["kind"], "scope");
        assert_eq!(record["calls"].as_array().unwrap().len(), 3);
        assert_eq!(
            record["terminal"],
            json!({"kind":"denied","call":3,"operation":operation})
        );
        let same = denied_replay(&dir, "--replay-denials", operation);
        assert_eq!(same["outcome"], "budget_denied");
        assert_eq!(same["replay"]["difference"], Value::Null);
    }
    let changed = denied_replay(&dir, "--replay-denials", "file_stat");
    assert_eq!(changed["outcome"], "replay_differs");
    assert_eq!(
        changed["replay"]["difference"],
        json!({"call":3,"recorded":"file_stat","actual":"file_list"})
    );
}
