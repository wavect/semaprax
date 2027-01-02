//! File metadata, listings and the single write under `run --caps --policy`:
//! independent grants, budgets, refused links and publication after settlement.
use crate::{piped_command, temp_dir::TempDir};
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};

const STAT: &str = "file_stat(path, byte_len(path)) == 21usize";
#[cfg(unix)]
const LIST: &str = "let owned = file_list(path, byte_len(path), 64usize);
    let data = bytes_as_slice(owned);
    let view = byte_range(data, 0usize, byte_len(data));
    stdout_append(view) == byte_len(view)";
#[cfg(unix)]
const READ: &str = "let owned = file_read(path, byte_len(path), 64usize);
    byte_len(bytes_as_slice(owned)) == 5usize";
const WRITE: &str = "let text = arg_utf8(1usize);
    let data = str_as_bytes(text);
    let count = file_write_new(path, byte_len(path), data, byte_len(data));
    count == byte_len(data)";

/// A command whose `path` is its first argument. `effects` are in canonical
/// order, and the module permits no others.
fn source(effects: &str, body: &str) -> String {
    format!(
        "module test.policy_updates;
permit {{ {effects} }}
@id(\"line.run\")
fn run() -> bool uses {{ {effects} }} {{
    let name = arg_utf8(0usize);
    let path = str_as_bytes(name);
    {body}
}}
@id(\"main\") fn main() -> i64 {{ 0 }}
"
    )
}

const INSPECT: &str = "fs.read, process.args.read";
#[cfg(unix)]
const LISTING: &str = "fs.read, process.args.read, process.stdout.write";
const CREATE: &str = "fs.write, process.args.read";
#[cfg(unix)]
const CREATE_LOUD: &str = "fs.write, process.args.read, process.stdout.write";

fn workspace() -> TempDir {
    let dir = TempDir::new("policy-updates");
    for name in ["data/deep", "data-private", "out", "away"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    for (path, text) in [
        ("data/b.txt", "bravo"),
        ("data/a.txt", "alpha"),
        ("data-private/s.txt", "apart"),
        ("away/s.txt", "apart"),
    ] {
        std::fs::write(dir.join(path), text).unwrap();
    }
    dir
}

fn policy(scopes: Value) -> Value {
    let mut policy = json!({"schema":"semaprax.command-policy.v1","entry":"line.run"});
    for (name, scope) in scopes.as_object().unwrap() {
        policy[name.as_str()] = scope.clone();
    }
    policy
}

fn stat_scope() -> Value {
    json!({"stat":{"directories":["data"],"max_calls":2}})
}

#[cfg(unix)]
fn list_scope() -> Value {
    json!({"list":{"directories":["data"],"max_calls":2,"max_bytes":64}})
}

fn write_scope() -> Value {
    json!({"write":{"directories":["out"],"max_calls":1,"max_bytes":16}})
}

fn run(
    dir: &Path,
    source: &str,
    policy: &Value,
    caps: &str,
    flags: &[&str],
    args: &[&str],
) -> Output {
    std::fs::write(dir.join("app.spx"), source).unwrap();
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command
        .current_dir(dir)
        .args(["run", "app.spx", "--caps", caps, "--policy", "policy.json"])
        .args(flags)
        .arg("--")
        .args(args);
    piped_command::run(&mut command, b"").0
}

#[cfg(unix)]
fn receipt(dir: &Path, source: &str, policy: &Value, caps: &str, args: &[&str]) -> Value {
    let out = run(dir, source, policy, caps, &["--json"], args);
    assert!(out.stderr.is_empty(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// Every entry, hidden ones included, so that a leftover temporary shows.
#[cfg(unix)]
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
fn assert_failure(receipt: &Value, effect: &str, kind: &str) {
    assert_eq!(receipt["failure"]["effect"], effect, "{receipt}");
    assert_eq!(receipt["failure"]["kind"], kind, "{receipt}");
    assert_eq!(receipt["outcome"], "budget_denied", "{receipt}");
    assert_eq!(receipt["stdout_bytes"], 0, "{receipt}");
}

#[cfg(unix)]
#[test]
fn command_policy_updates_grants_are_independent() {
    let dir = workspace();
    let stat = (INSPECT, STAT, "fs.stat", stat_scope());
    let list = (LISTING, LIST, "fs.list", list_scope());
    let read = (
        INSPECT,
        READ,
        "fs.read",
        json!({"files":{"directories":["data"],"max_reads":2,"max_bytes":64}}),
    );
    let base = "process.args.read,process.stdout.write";
    for (effects, body, operation, _) in [&stat, &list, &read] {
        let target = if *operation == "fs.list" {
            "data"
        } else {
            "data/a.txt"
        };
        for (_, _, grant, scope) in [&stat, &list, &read] {
            let caps = format!("{base},{grant}");
            let program = source(effects, body);
            let row = receipt(&dir, &program, &policy(scope.clone()), &caps, &[target]);
            if operation == grant {
                assert_eq!(row["outcome"], "true", "{row}");
            } else if *grant == "fs.read" {
                // The read-only grant keeps its own refusal.
                assert_failure(&row, "fs.read", "scope");
            } else {
                assert_failure(&row, operation, "ungranted");
            }
        }
        // A write grant does not even admit a module that inspects files.
        let caps = format!("{base},fs.write");
        let out = run(
            &dir,
            &source(effects, body),
            &policy(write_scope()),
            &caps,
            &[],
            &[target],
        );
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("SPX-F102"));
    }
    // No other grant admits a module that writes.
    for (_, _, grant, scope) in [&stat, &list, &read] {
        let caps = format!("{base},{grant}");
        let out = run(
            &dir,
            &source(CREATE, WRITE),
            &policy(scope.clone()),
            &caps,
            &[],
            &["out/new.txt", "fresh"],
        );
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("SPX-F102"));
    }
    assert!(entries(&dir.join("out")).is_empty());
}

#[cfg(unix)]
#[test]
fn command_policy_updates_listing_is_sorted_and_bounded() {
    let dir = workspace();
    let program = source(LISTING, LIST);
    let caps = "process.args.read,process.stdout.write,fs.list";
    let out = run(&dir, &program, &policy(list_scope()), caps, &[], &["data"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, b"a.txt\0b.txt\0deep\0");
    // Exactly the 17 listed bytes are admitted, and one byte less is not.
    for (max, outcome) in [(17, "true"), (16, "budget_denied")] {
        let mut limited = policy(list_scope());
        limited["list"]["max_bytes"] = json!(max);
        let row = receipt(&dir, &program, &limited, caps, &["data"]);
        assert_eq!(row["outcome"], outcome, "{row}");
        if max == 17 {
            assert_eq!(row["used"]["list_bytes"], 17);
        } else {
            assert_failure(&row, "fs.list", "maximum_bytes");
        }
    }
    let twice = source(
        INSPECT,
        "let first = file_stat(path, byte_len(path));
    let second = file_stat(path, byte_len(path));
    first == second",
    );
    let caps = "process.args.read,fs.stat";
    for (max, used) in [(2, 2), (1, 1)] {
        let mut limited = policy(stat_scope());
        limited["stat"]["max_calls"] = json!(max);
        let row = receipt(&dir, &twice, &limited, caps, &["data/a.txt"]);
        assert_eq!(row["used"]["stat"], used, "{row}");
        if max == 1 {
            assert_failure(&row, "fs.stat", "maximum");
        }
    }
}

#[cfg(unix)]
#[test]
fn command_policy_updates_refuses_links_and_escapes() {
    use std::os::unix::fs::symlink;
    let dir = workspace();
    for root in ["data", "out"] {
        symlink("../away", dir.join(root).join("link")).unwrap();
        symlink("../away/s.txt", dir.join(root).join("leaf")).unwrap();
        symlink("../away/none", dir.join(root).join("dangling")).unwrap();
    }
    let before = entries(&dir.join("out"));
    let rows = [
        (INSPECT, STAT, "fs.stat", stat_scope(), "data"),
        (LISTING, LIST, "fs.list", list_scope(), "data"),
        (CREATE, WRITE, "fs.write", write_scope(), "out"),
    ];
    for (effects, body, grant, scope, root) in rows {
        let caps = format!("process.args.read,process.stdout.write,{grant}");
        for path in [
            format!("{root}/leaf"),
            format!("{root}/dangling"),
            format!("{root}/link/s.txt"),
            format!("{root}/../away/s.txt"),
            format!("{root}-private/s.txt"),
            "away/s.txt".to_owned(),
            "away/none".to_owned(),
            "/etc/hosts".to_owned(),
            ".".to_owned(),
            String::new(),
        ] {
            let program = source(effects, body);
            let row = receipt(&dir, &program, &policy(scope.clone()), &caps, &[&path, "x"]);
            assert_failure(&row, grant, "scope");
        }
    }
    assert_eq!(entries(&dir.join("out")), before);
    assert_eq!(entries(&dir.join("away")), ["s.txt"]);
    assert_eq!(std::fs::read(dir.join("away/s.txt")).unwrap(), b"apart");
    // A granted directory that is a link is never opened.
    let linked = policy(json!({"stat":{"directories":["data/link"],"max_calls":1}}));
    let out = run(
        &dir,
        &source(INSPECT, STAT),
        &linked,
        "process.args.read,fs.stat",
        &[],
        &["data/link/s.txt"],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot hold"));
}

#[cfg(unix)]
#[test]
fn command_policy_updates_publishes_one_write_only_after_success() {
    let dir = workspace();
    let caps = "process.args.read,process.stdout.write,fs.write";
    let args = ["out/new.txt", "fresh"];
    let empty = |reason: &str| assert!(entries(&dir.join("out")).is_empty(), "{reason}");

    // Each run stages the write and then fails.
    let late = WRITE.replace(
        "count == byte_len(data)",
        "let absent = arg_utf8(9usize);
    let rest = str_as_bytes(absent);
    count == byte_len(rest)",
    );
    let twice = WRITE.replace(
        "count == byte_len(data)",
        "count == file_write_new(data, byte_len(data), data, byte_len(data))",
    );
    let removed = WRITE.replace(
        "count == byte_len(data)",
        "count == file_remove(path, byte_len(path))",
    );
    let write = policy(write_scope());
    let row = receipt(&dir, &source(CREATE, &late), &write, caps, &args);
    assert_eq!(row["outcome"], "language_failure", "{row}");
    assert_eq!(row["used"]["write"], 1);
    assert_eq!(row["published_files"], 0);
    empty("language failure");
    let row = receipt(&dir, &source(CREATE, &twice), &write, caps, &args);
    assert_failure(&row, "fs.write", "maximum");
    empty("second write");
    let row = receipt(&dir, &source(CREATE, &removed), &write, caps, &args);
    assert_failure(&row, "fs.write", "unsupported");
    empty("unsupported write");

    let loud = source(
        CREATE_LOUD,
        &WRITE.replace(
            "count == byte_len(data)",
            "let view = byte_range(data, 0usize, count);
    stdout_append(view) == count",
        ),
    );
    let mut quiet = policy(write_scope());
    quiet["publication"] = json!({"stdout":0});
    let row = receipt(&dir, &loud, &quiet, caps, &args);
    assert_eq!(row["outcome"], "publication_denied", "{row}");
    empty("denied output");

    let mut small = policy(write_scope());
    small["write"]["max_bytes"] = json!(4);
    let row = receipt(&dir, &source(CREATE, WRITE), &small, caps, &args);
    assert_failure(&row, "fs.write", "maximum_bytes");
    empty("byte budget");

    let row = receipt(&dir, &loud, &write, caps, &args);
    assert_eq!(row["outcome"], "true", "{row}");
    assert_eq!(row["used"]["write_bytes"], 5);
    assert_eq!(row["published_files"], 1);
    assert_eq!(entries(&dir.join("out")), ["new.txt"]);
    // An existing file is never replaced.
    let row = receipt(
        &dir,
        &source(CREATE, WRITE),
        &write,
        caps,
        &["out/new.txt", "other"],
    );
    assert_eq!(row["outcome"], "language_failure", "{row}");
    assert_eq!(std::fs::read(dir.join("out/new.txt")).unwrap(), b"fresh");
    assert_eq!(entries(&dir.join("out")), ["new.txt"]);
}

#[cfg(unix)]
#[test]
fn command_policy_updates_conflict_keeps_the_other_file() {
    use semaprax::filesystem_provider::{
        FileFailure, FileGrant, FileOperation, FileProvider, FileUpdateReason, FileUpdateSpec,
        FileUpdates,
    };
    use std::os::unix::fs::symlink;
    let dir = workspace();
    let spec = FileUpdateSpec {
        write: Some(FileGrant {
            directories: vec!["out".into()],
            max_calls: 1,
            max_bytes: 16,
        }),
        ..FileUpdateSpec::default()
    };
    let staged = |path: &[u8]| {
        let mut files = FileUpdates::open(&dir, &spec).unwrap();
        assert_eq!(files.write_new(path, b"mine"), Ok(4));
        files
    };
    let conflict = |mut files: FileUpdates| {
        assert!(!files.finish(true));
        assert!(!files.published());
        let denial = files.denial().unwrap();
        assert_eq!(denial.operation, FileOperation::WriteNew);
        assert_eq!(denial.reason, FileUpdateReason::Conflict);
    };
    // Nothing is visible while the write is staged, and another writer wins.
    let files = staged(b"out/new.txt");
    assert!(entries(&dir.join("out")).is_empty());
    std::fs::write(dir.join("out/new.txt"), "theirs").unwrap();
    conflict(files);
    assert_eq!(std::fs::read(dir.join("out/new.txt")).unwrap(), b"theirs");
    assert_eq!(entries(&dir.join("out")), ["new.txt"]);

    // A link that takes the destination or its directory is not followed.
    let files = staged(b"out/late.txt");
    symlink("../away/late.txt", dir.join("out/late.txt")).unwrap();
    conflict(files);
    std::fs::create_dir(dir.join("out/sub")).unwrap();
    let files = staged(b"out/sub/late.txt");
    std::fs::remove_dir(dir.join("out/sub")).unwrap();
    symlink("../away", dir.join("out/sub")).unwrap();
    conflict(files);
    assert_eq!(entries(&dir.join("away")), ["s.txt"]);

    // The held directory receives the file even when its name moves.
    let mut files = staged(b"out/moved.txt");
    assert_eq!(
        files.read(b"out/new.txt", 64),
        Err(FileFailure::AuthorityDenied)
    );
    assert!(!files.finish(true), "a refusal prevents publication");
    let mut files = staged(b"out/moved.txt");
    std::fs::rename(dir.join("out"), dir.join("held")).unwrap();
    symlink("away", dir.join("out")).unwrap();
    assert!(files.finish(true) && files.published());
    assert_eq!(std::fs::read(dir.join("held/moved.txt")).unwrap(), b"mine");
    assert_eq!(entries(&dir.join("away")), ["s.txt"]);
}

#[test]
fn command_policy_updates_admission_is_explicit() {
    let dir = workspace();
    let refused = |source: &str, policy: &Value, caps: &str, flags: &[&str], reason: &str| {
        let out = run(&dir, source, policy, caps, flags, &["out/new.txt", "x"]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(text.contains(reason), "{reason}: {text}");
        assert!(!dir.join("out/new.txt").exists());
    };
    let create = source(CREATE, WRITE);
    let caps = "process.args.read,fs.write";
    let write = policy(write_scope());
    for (policy, caps) in [
        (&write, "process.args.read"),
        (&policy(json!({})), caps),
        (&write, "process.args.read,fs.write,fs.stat"),
        (&policy(stat_scope()), caps),
    ] {
        refused(&create, policy, caps, &[], "require each other");
    }
    for (field, value) in [
        ("max_calls", json!(2)),
        ("max_bytes", json!(65537)),
        ("max_bytes", json!(null)),
        ("directories", json!(["."])),
        ("directories", json!(["/etc"])),
        ("directories", json!(["out", "out"])),
        ("replace", json!(1)),
    ] {
        let mut bad = write.clone();
        bad["write"][field] = value;
        refused(&create, &bad, caps, &[], "command policy refused");
    }
    for mode in ["--native", "--wasm"] {
        refused(&create, &write, caps, &[mode], "require the interpreter");
    }
    refused(
        &create,
        &write,
        caps,
        &["--record", "run.json"],
        "recordings do not cover",
    );
    refused(
        &create,
        &write,
        caps,
        &["--deadline-ms", "5000"],
        "cannot run under",
    );
    // A flow policy sees metadata as file input and the write as a sink.
    for (effects, body, scopes, caps, protect) in [
        (CREATE, WRITE, write_scope(), caps, "process.args.read"),
        (
            "fs.read, process.args.read, process.stdout.write",
            "let size = file_stat(path, byte_len(path));
    let view = byte_range(path, 0usize, 1usize);
    size > 0usize && stdout_append(view) == 1usize",
            stat_scope(),
            "process.args.read,process.stdout.write,fs.stat",
            "fs.read",
        ),
    ] {
        let mut guarded = policy(scopes);
        guarded["flow"] = json!({"protect":[protect],"release":[]});
        refused(&source(effects, body), &guarded, caps, &[], "flow denied");
    }

    let out = run(&dir, &create, &write, caps, &["--policy-preview"], &["x"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        preview["write"],
        json!({"directories":1,"max_calls":1,"max_bytes":16})
    );
    assert_eq!(preview["granted"], json!(["process.args.read", "fs.write"]));
    assert!(!dir.join("out/new.txt").exists());

    // Hosts without directory-relative opens refuse every live run.
    if !cfg!(unix) {
        refused(&create, &write, caps, &[], "cannot hold");
        let stat = policy(stat_scope());
        let caps = "process.args.read,fs.stat";
        refused(&source(INSPECT, STAT), &stat, caps, &[], "cannot hold");
    }
}

#[cfg(unix)]
#[test]
fn command_policy_updates_refuses_replaced_parent_before_publication() {
    use semaprax::filesystem_provider::{FileGrant, FileProvider, FileUpdateSpec, FileUpdates};
    let dir = workspace();
    std::fs::create_dir(dir.join("out/inner")).unwrap();
    let spec = FileUpdateSpec {
        write: Some(FileGrant {
            directories: vec!["out".to_owned()],
            max_calls: 1,
            max_bytes: 16,
        }),
        ..FileUpdateSpec::default()
    };
    let mut updates = FileUpdates::open(&dir, &spec).unwrap();
    assert_eq!(updates.write_new(b"out/inner/result", b"complete"), Ok(8));
    std::fs::rename(dir.join("out/inner"), dir.join("out/original")).unwrap();
    std::fs::create_dir(dir.join("out/inner")).unwrap();
    assert!(!updates.finish(true));
    assert!(!updates.published());
    assert!(!dir.join("out/inner/result").exists());
    assert!(!dir.join("out/original/result").exists());
}
