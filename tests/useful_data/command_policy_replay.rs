//! `run --caps --policy` with `--record` and `--replay`. The program copies its
//! stdin and then the file that its first argument names to stdout.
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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
        ("\"max\":64", "\"max\":65537"),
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
    std::fs::write(dir.join("bad.json"), " ".repeat(8 * 1024 * 1024 + 1)).unwrap();
    refused(
        &run(&dir, &["--replay", "bad.json"], b""),
        "exceeds its bound",
    );
}
