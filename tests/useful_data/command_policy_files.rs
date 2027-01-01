//! File reads under `run --caps --policy`: the directory allowlist and every
//! way out of it. The program prints the file that its first argument names.
use crate::{piped_command, temp_dir::TempDir};
#[cfg(unix)]
use semaprax::filesystem_provider::{FileFailure, FileProvider, FileReadAllowlist, FileReadDenial};
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};

const CAT: &str = r#"
module test.policy_files;
permit { fs.read, process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.show")
fn show(index: usize) -> bool uses { fs.read, process.args.read, process.stdout.write } {
    let name = arg_utf8(index);
    let path = str_as_bytes(name);
    let owned = file_read(path, byte_len(path), 64usize);
    let data = bytes_as_slice(owned);
    let view = byte_range(data, 0usize, byte_len(data));
    stdout_append(view) == byte_len(view)
}
@id("line.run")
fn run() -> bool uses { fs.read, process.args.read, process.stdout.write } {
    show(0usize) && (args_len() < 2usize || show(1usize))
}
@id("main") fn main() -> i64 { 0 }
"#;
const CAPS: &str = "process.args.read,process.stdout.write,fs.read";
const SECRET: &str = "outside secret";
#[cfg(unix)]
const FAILED: &[u8] =
    b"SEMAPRAX language command failed\n  denied fs.read: outside the allowed directories\n";

fn policy() -> Value {
    json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
        "files":{"directories":["data"],"max_reads":2,"max_bytes":16}})
}

/// `data` is allowed. `data-private` shares its prefix, and `out` holds the
/// file that no spelling may reach.
fn workspace() -> TempDir {
    let dir = TempDir::new("policy-files");
    for name in ["data/deep", "data-private", "out"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    for (path, text) in [
        ("app.spx", CAT),
        ("data/a.txt", "alpha"),
        ("data/deep/b.txt", "beta"),
        ("data/long.txt", "twenty bytes of text"),
        ("data-private/s.txt", SECRET),
        ("out/s.txt", SECRET),
    ] {
        std::fs::write(dir.join(path), text).unwrap();
    }
    dir
}

fn run(dir: &Path, policy: &Value, caps: &str, flags: &[&str], args: &[&str]) -> Output {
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
fn receipt(dir: &Path, policy: &Value, args: &[&str]) -> Value {
    let out = run(dir, policy, CAPS, &["--json"], args);
    assert!(out.stderr.is_empty(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// The complete visible result of a refusal, which must not vary.
#[cfg(unix)]
fn assert_out_of_scope(dir: &Path, path: &str) {
    let out = run(dir, &policy(), CAPS, &[], &[path]);
    assert_eq!(out.status.code(), Some(2), "{path}: {out:?}");
    assert!(out.stdout.is_empty(), "{path}: {out:?}");
    assert_eq!(out.stderr, FAILED, "{path}");
    let mut denied = receipt(dir, &policy(), &[path]);
    // Steps count the path bytes that the program itself walked.
    denied.as_object_mut().unwrap().remove("steps");
    assert_eq!(
        denied,
        json!({"schema":"semaprax.command-run.v1","authority":"none","entry":"line.run",
            "outcome":"budget_denied",
            "used":{"args":1,"stdin":0,"stdout":0,"stderr":0,"files":0,"file_bytes":0},
            "failure":{"kind":"scope","function":null,"effect":"fs.read","used":0,"limit":2},
            "stdout_bytes":0,"stderr_bytes":0}),
        "{path}"
    );
}

#[cfg(unix)]
#[test]
fn command_policy_files_reads_inside_the_allowlist_and_meters_them() {
    let dir = workspace();
    let out = run(
        &dir,
        &policy(),
        CAPS,
        &[],
        &["data/a.txt", "data/deep/b.txt"],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, b"alphabeta");
    let done = receipt(&dir, &policy(), &["data/a.txt", "data/deep/b.txt"]);
    assert_eq!(done["outcome"], "true");
    assert_eq!(done["used"]["files"], 2);
    assert_eq!(done["used"]["file_bytes"], 9);

    let mut one = policy();
    one["files"]["max_reads"] = json!(1);
    let denied = receipt(&dir, &one, &["data/a.txt", "data/deep/b.txt"]);
    assert_eq!(denied["outcome"], "budget_denied");
    assert_eq!(
        denied["failure"],
        json!({"kind":"maximum","function":null,"effect":"fs.read","used":1,"limit":1})
    );
    assert_eq!(denied["stdout_bytes"], 0);

    // Exactly the byte budget is admitted, and one byte more is not.
    for (max, outcome) in [(9, "true"), (8, "budget_denied")] {
        let mut bytes = policy();
        bytes["files"]["max_bytes"] = json!(max);
        let done = receipt(&dir, &bytes, &["data/a.txt", "data/deep/b.txt"]);
        assert_eq!(done["outcome"], outcome, "{done}");
    }
    let long = receipt(&dir, &policy(), &["data/long.txt"]);
    assert_eq!(
        long["failure"],
        json!({"kind":"maximum_bytes","function":null,"effect":"fs.read","used":0,"limit":16})
    );
    // The text spelling goes through the same allowlist.
    let text = CAT.replace(
        "    let owned = file_read(path, byte_len(path), 64usize);\n    let data = bytes_as_slice(owned);",
        "    let owned = file_read_text(name);\n    let text = string_as_str(owned);\n    let data = str_as_bytes(text);",
    );
    assert_ne!(text, CAT);
    std::fs::write(dir.join("app.spx"), text).unwrap();
    let out = run(&dir, &policy(), CAPS, &[], &["data/a.txt"]);
    assert_eq!(out.stdout, b"alpha", "{out:?}");
    assert_out_of_scope(&dir, "out/s.txt");
    std::fs::write(dir.join("app.spx"), CAT).unwrap();
    // A missing file inside the allowlist is an ordinary language failure.
    let missing = receipt(&dir, &policy(), &["data/none.txt"]);
    assert_eq!(missing["outcome"], "language_failure");
    assert_eq!(missing["used"]["files"], 1);
}

#[cfg(unix)]
#[test]
fn command_policy_files_refuses_every_escape_alike() {
    use std::os::unix::fs::symlink;
    let dir = workspace();
    let absolute = dir.join("out/s.txt").to_str().unwrap().to_owned();
    symlink(&absolute, dir.join("data/link.txt")).unwrap();
    symlink("../out", dir.join("data/linkdir")).unwrap();
    symlink("../out/none.txt", dir.join("data/dangling.txt")).unwrap();
    symlink("a.txt", dir.join("data/inner.txt")).unwrap();
    for path in [
        // Outside, present and absent.
        "out/s.txt",
        "out/none.txt",
        "none/none.txt",
        "app.spx",
        // A shared string prefix is no match.
        "data-private/s.txt",
        "data-private/none.txt",
        "data",
        "dat/a.txt",
        // Parent, current and empty components, and absolute spellings.
        "data/../out/s.txt",
        "data/../out/none.txt",
        "../out/s.txt",
        "data/./a.txt",
        "data//a.txt",
        "data/",
        "/etc/hosts",
        "/none",
        absolute.as_str(),
        "",
        // Links at either position, dangling ones, and links that stay inside.
        "data/link.txt",
        "data/linkdir/s.txt",
        "data/linkdir/none.txt",
        "data/dangling.txt",
        "data/inner.txt",
        // Not a regular file.
        "data/deep",
    ] {
        assert_out_of_scope(&dir, path);
    }
    // An empty list allows nothing.
    let mut none = policy();
    none["files"]["directories"] = json!([]);
    assert_eq!(
        receipt(&dir, &none, &["data/a.txt"])["failure"]["kind"],
        "scope"
    );
}

#[cfg(unix)]
#[test]
fn command_policy_files_holds_directories_against_swapped_links() {
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = workspace();
    let allow = |directories: &[&str]| {
        let directories: Vec<_> = directories.iter().map(|d| d.to_string()).collect();
        FileReadAllowlist::open(&dir, &directories, 64, 4096)
    };
    // Swapped after the directory was opened: the held directory is read, and
    // a component below it is resolved anew without following the link.
    let mut held = allow(&["data"]).unwrap();
    std::fs::rename(dir.join("data"), dir.join("moved")).unwrap();
    symlink("out", dir.join("data")).unwrap();
    assert_eq!(held.read(b"data/a.txt", 64).unwrap(), b"alpha");
    assert_eq!(held.read(b"data/s.txt", 64), Err(FileFailure::NotFound));
    std::fs::remove_dir_all(dir.join("moved/deep")).unwrap();
    symlink("../out", dir.join("moved/deep")).unwrap();
    assert_eq!(
        held.read(b"data/deep/s.txt", 64),
        Err(FileFailure::AuthorityDenied)
    );
    assert_eq!(held.denial(), Some(FileReadDenial::Scope));
    // An allowed directory that is a link, or lies behind one, is never opened.
    assert!(allow(&["data"]).is_err());
    assert!(allow(&["moved/deep"]).is_err());
    for bad in ["", ".", "..", "/", "moved/../out", "moved/"] {
        assert!(allow(&[bad]).is_err(), "{bad}");
    }

    // Swap a component while reads run. No read may return the other file.
    std::fs::create_dir(dir.join("moved/real")).unwrap();
    std::fs::write(dir.join("moved/real/s.txt"), "inside").unwrap();
    let (real, spare, link) = (
        dir.join("moved/real"),
        dir.join("moved/spare"),
        dir.join("moved/link"),
    );
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                std::fs::rename(&real, &spare).unwrap();
                symlink("../out", &real).unwrap();
                std::fs::rename(&real, &link).unwrap();
                std::fs::rename(&spare, &real).unwrap();
                std::fs::remove_file(&link).unwrap();
            }
        });
        let mut leaked = None;
        for _ in 0..2000 {
            let read = allow(&["moved"]).unwrap().read(b"moved/real/s.txt", 64);
            leaked = leaked.or(read.ok().filter(|bytes| bytes != b"inside"));
        }
        stop.store(true, Ordering::Relaxed);
        assert_eq!(leaked, None);
    });
}

#[test]
fn command_policy_files_admission_is_explicit() {
    let dir = workspace();
    let refused = |policy: &Value, caps: &str, flags: &[&str]| {
        let out = run(&dir, policy, caps, flags, &["data/a.txt"]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    let ungranted = "process.args.read,process.stdout.write";
    let mut absent = policy();
    absent.as_object_mut().unwrap().remove("files");
    for (policy, caps) in [(&policy(), ungranted), (&absent, CAPS)] {
        assert!(refused(policy, caps, &[]).contains("require each other"));
    }
    // Without the grant a module that permits file reads is not admitted.
    let out = run(&dir, &absent, ungranted, &[], &["data/a.txt"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("SPX-F102"));
    // No compiled profile combines file reads with arguments or output.
    for mode in ["--native", "--wasm"] {
        for flags in [&[mode][..], &[mode, "--policy-preview"]] {
            assert!(refused(&policy(), CAPS, flags).contains("compiled file reads take no"));
        }
    }
    for files in [
        json!(null),
        json!([["data"], 1, 1]),
        json!({"directories":["data"],"max_reads":1}),
        json!({"directories":"data","max_reads":1,"max_bytes":1}),
        json!({"directories":["data"],"max_reads":null,"max_bytes":1}),
        json!({"directories":["data"],"max_reads":1,"max_bytes":1,"follow":1}),
        json!({"directories":["data"],"max_reads":65,"max_bytes":1}),
        json!({"directories":["data"],"max_reads":1,"max_bytes":1048577}),
        json!({"directories":["data","data"],"max_reads":1,"max_bytes":1}),
        json!({"directories":["/etc"],"max_reads":1,"max_bytes":1}),
        json!({"directories":["data/.."],"max_reads":1,"max_bytes":1}),
        json!({"directories":["."],"max_reads":1,"max_bytes":1}),
    ] {
        let mut bad = policy();
        bad["files"] = files;
        assert!(refused(&bad, CAPS, &[]).contains("command policy refused"));
    }
    let mut missing = policy();
    missing["files"]["directories"] = json!(["none"]);
    assert!(refused(&missing, CAPS, &[]).contains("cannot hold the allowed directories"));

    let out = run(&dir, &policy(), CAPS, &["--policy-preview"], &["x"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        preview["files"],
        json!({"directories":1,"max_reads":2,"max_bytes":16})
    );
}
