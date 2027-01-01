//! Scoped file reads under `run --caps --policy` on the compiled engines. Each
//! case runs on the interpreter, a native executable and Core Wasm, which must
//! agree on the limits and on the one visible form of a refusal.
#[cfg(unix)]
use crate::backend_tools::command_available;
use crate::{piped_command, temp_dir::TempDir};
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};

const SECRET: &str = "outside secret";

/// A command that reads each path in order, and returns whether the file
/// begins with the given byte and has the given length.
fn source(reads: &[(&str, u8, usize)]) -> String {
    let mut body = String::new();
    let mut checks = Vec::new();
    for (index, (path, first, length)) in reads.iter().enumerate() {
        let bytes: Vec<_> = path.bytes().map(|byte| format!("{byte}u8")).collect();
        body += &format!(
            "    let path{index} = [{}];\n    let data{index} = file_read(array_as_slice(path{index}), {}usize, 64usize);\n    let view{index} = bytes_as_slice(data{index});\n",
            bytes.join(", "),
            path.len()
        );
        checks.push(format!(
            "first(view{index}) == {first}u8 && byte_len(view{index}) == {length}usize"
        ));
    }
    format!(
        r#"module test.policy_compiled_files;
permit {{ fs.read }}
@id("file.first")
fn first(view: borrow Slice<u8>) -> u8 {{
    match byte_get(view, 0usize) {{ Option::Some {{ value }} => value, Option::None {{}} => 0u8, }}
}}
@id("file.run")
fn run() -> bool uses {{ fs.read }} {{
{body}    {}
}}
@id("main") fn main() -> i64 {{ 0 }}
"#,
        checks.join(" && ")
    )
}

fn policy(max_reads: usize, max_bytes: usize) -> Value {
    json!({"schema":"semaprax.command-policy.v1","entry":"file.run",
        "files":{"directories":["data"],"max_reads":max_reads,"max_bytes":max_bytes}})
}

fn workspace() -> TempDir {
    let dir = TempDir::new("policy-compiled-files");
    for name in ["data/deep", "data-private", "out"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    for (path, text) in [
        ("data/a.txt", "alpha"),
        ("data/deep/b.txt", "beta"),
        ("data-private/s.txt", SECRET),
        ("out/a.txt", SECRET),
    ] {
        std::fs::write(dir.join(path), text).unwrap();
    }
    dir
}

fn command(dir: &Path, text: &str, policy: &Value, flags: &[&str]) -> Command {
    command_with_caps(dir, text, policy, flags, "fs.read")
}

fn command_with_caps(
    dir: &Path,
    text: &str,
    policy: &Value,
    flags: &[&str],
    caps: &str,
) -> Command {
    std::fs::write(dir.join("app.spx"), text).unwrap();
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command
        .current_dir(dir)
        .args(["run", "app.spx", "--caps", caps, "--policy", "policy.json"]);
    command.args(flags);
    command
}

fn run(dir: &Path, text: &str, policy: &Value, flags: &[&str]) -> Output {
    piped_command::run(&mut command(dir, text, policy, flags), b"").0
}

/// The flags of each engine that this host can run.
#[cfg(unix)]
fn engines() -> Vec<&'static [&'static str]> {
    for tool in ["clang", "node"] {
        assert!(
            command_available(tool),
            "this focused backend gate requires {tool}"
        );
    }
    let engines: Vec<&'static [&'static str]> = vec![&[], &["--native"], &["--wasm"]];
    engines
}

#[cfg(unix)]
#[test]
fn compiled_file_reads_share_exact_limits_with_the_interpreter() {
    let dir = workspace();
    let both = source(&[("data/a.txt", b'a', 5), ("data/deep/b.txt", b'b', 4)]);
    let wrong = source(&[("data/a.txt", b'z', 5)]);
    let missing = source(&[("data/none.txt", b'a', 5)]);
    for flags in engines() {
        // Two reads and nine bytes are exactly enough.
        let out = run(&dir, &both, &policy(2, 9), flags);
        assert_eq!(out.status.code(), Some(0), "{flags:?}: {out:?}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
        for (limits, reason) in [
            (policy(1, 9), "denied fs.read: limit 1, used 1"),
            (policy(2, 8), "denied fs.read: limit 8 bytes, used 5"),
        ] {
            let out = run(&dir, &both, &limits, flags);
            assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
            assert!(out.stdout.is_empty(), "{flags:?}: {out:?}");
            assert_eq!(
                String::from_utf8_lossy(&out.stderr),
                format!("SEMAPRAX language command failed\n  {reason}\n"),
                "{flags:?}"
            );
        }
        let out = run(&dir, &wrong, &policy(2, 9), flags);
        assert_eq!(out.status.code(), Some(1), "{flags:?}: {out:?}");
        // A missing file in scope is a language failure and no denial.
        let out = run(&dir, &missing, &policy(2, 9), flags);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{flags:?}: {out:?}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(!text.contains("denied") && !text.contains("none"), "{text}");
        if !flags.is_empty() {
            assert!(text.contains("semaprax.filesystem.v1/2"), "{text}");
        }
    }
}

#[cfg(unix)]
#[test]
fn compiled_file_reads_refuse_every_escape_alike() {
    use std::os::unix::fs::symlink;
    let dir = workspace();
    symlink("../out/a.txt", dir.join("data/link.txt")).unwrap();
    symlink("../out", dir.join("data/linkdir")).unwrap();
    symlink("a.txt", dir.join("data/inner.txt")).unwrap();
    for path in [
        "out/a.txt",
        "out/none.txt",
        "data-private/s.txt",
        "data/../out/a.txt",
        "/etc/hosts",
        "data/link.txt",
        "data/linkdir/a.txt",
        "data/inner.txt",
        "data/deep",
    ] {
        // The program would return true if the read after it succeeded.
        let text = source(&[(path, b'o', SECRET.len()), ("data/a.txt", b'a', 5)]);
        for flags in engines() {
            let out = run(&dir, &text, &policy(2, 64), flags);
            assert_eq!(out.status.code(), Some(2), "{path} {flags:?}: {out:?}");
            assert!(out.stdout.is_empty(), "{path} {flags:?}: {out:?}");
            assert_eq!(
                String::from_utf8_lossy(&out.stderr),
                "SEMAPRAX language command failed\n  denied fs.read: outside the allowed directories\n",
                "{path} {flags:?}"
            );
        }
    }
}

/// The directories are held before a tool starts. A wrapper of that tool swaps
/// the name for a link, and the child must still read the held directory.
#[cfg(unix)]
#[test]
fn compiled_file_reads_keep_the_held_directory_after_a_swap() {
    use std::os::unix::fs::PermissionsExt;
    let text = source(&[("data/a.txt", b'a', 5)]);
    for (tool, flag) in [("clang", "--native"), ("node", "--wasm")] {
        assert!(
            command_available(tool),
            "this focused backend gate requires {tool}"
        );
        let dir = workspace();
        let path = std::env::var_os("PATH").unwrap();
        let real = std::env::split_paths(&path)
            .map(|directory| directory.join(tool))
            .find(|file| file.is_file())
            .unwrap();
        let tools = dir.join("tools");
        std::fs::create_dir(&tools).unwrap();
        let root = dir.join("");
        let root = root.to_str().unwrap();
        std::fs::write(
            tools.join(tool),
            format!(
                "#!/bin/sh\nif [ ! -e '{root}moved' ]; then\n  /bin/mv '{root}data' '{root}moved' && /bin/ln -s out '{root}data' || exit 9\nfi\nexec '{}' \"$@\"\n",
                real.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(tools.join(tool), std::fs::Permissions::from_mode(0o755)).unwrap();
        let search = std::env::join_paths(
            std::iter::once(tools.clone()).chain(std::env::split_paths(&path)),
        )
        .unwrap();
        let mut swapped = command(&dir, &text, &policy(1, 5), &[flag]);
        let out = piped_command::run(swapped.env("PATH", search), b"").0;
        assert!(dir.join("moved/a.txt").is_file(), "{flag}: {out:?}");
        assert!(dir.join("data").is_symlink(), "{flag}: {out:?}");
        assert_eq!(out.status.code(), Some(0), "{flag}: {out:?}");
        // A new run finds a link where the directory was, and holds nothing.
        let out = run(&dir, &text, &policy(1, 5), &[flag]);
        assert_eq!(out.status.code(), Some(2), "{flag}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("cannot hold"));
    }
}

#[cfg(unix)]
#[test]
fn compiled_file_wasm_deadline_stops_an_unresponsive_host() {
    use std::os::unix::fs::PermissionsExt;
    let dir = workspace();
    let tools = dir.join("tools");
    std::fs::create_dir(&tools).unwrap();
    let marker = dir.join("host-started");
    std::fs::write(
        tools.join("node"),
        format!(
            "#!/bin/sh\n: > '{}'; exec /bin/sleep 60\n",
            marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(tools.join("node"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let original = std::env::var_os("PATH").unwrap();
    let path = std::env::join_paths(std::iter::once(tools).chain(std::env::split_paths(&original)))
        .unwrap();
    let text = source(&[("data/a.txt", b'a', 5)]);
    let mut blocked = command(
        &dir,
        &text,
        &policy(1, 5),
        &["--wasm", "--deadline-ms", "10000"],
    );
    let out = piped_command::run(blocked.env("PATH", path), b"").0;
    assert!(marker.is_file(), "host was never reached: {out:?}");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("deadline exceeded"), "{stderr}");
    assert!(!stderr.contains("unconfirmed"), "{stderr}");
}

/// These need no toolchain: each is refused, or stops, before one starts.
#[test]
fn compiled_file_reads_admission_is_explicit() {
    let dir = workspace();
    let text = source(&[("data/a.txt", b'a', 5)]);
    let refused = |text: &str, policy: &Value, flags: &[&str], reason: &str| {
        let out = run(&dir, text, policy, flags);
        assert!(!out.status.success(), "{flags:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{flags:?}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(reason), "{flags:?}: {stderr}");
    };
    let limits = policy(1, 5);
    let mut framed = limits.clone();
    framed["calls"] = json!([{"function":"file.first","limits":{}}]);
    let wider = text.replace("{ fs.read }\n@id", "{ fs.read, process.stdout.write }\n@id");
    let mixed = text.replace(
        "    first(view0)",
        "    let text = file_read_text(\"data/a.txt\");\n    byte_len(str_as_bytes(string_as_str(text))) == 5usize && first(view0)",
    );
    assert!(wider != text && mixed != text);
    for engine in ["--native", "--wasm"] {
        let preview = [engine, "--policy-preview"];
        refused(&text, &framed, &preview, "neither call limits");
        refused(&wider, &limits, &preview, "fs.read and nothing else");
        refused(&mixed, &limits, &preview, "file_read_text");
        refused(
            &text,
            &limits,
            &[engine, "--", "data/a.txt"],
            "arguments require a positive process.args.read grant",
        );
        // Even a positive ordinary argument grant cannot widen the compiled
        // read-only ABI. Exercise its own refusal after the grant check.
        let mut granted = command_with_caps(
            &dir,
            &text,
            &limits,
            &[engine, "--", "data/a.txt"],
            "fs.read,process.args.read",
        );
        let out = piped_command::run(&mut granted, b"").0;
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("take no program arguments"),
            "{out:?}"
        );
        let mut missing = limits.clone();
        missing["files"]["directories"] = json!(["none"]);
        refused(&text, &missing, &[engine], "cannot hold");
        #[cfg(not(unix))]
        refused(&text, &limits, &[engine], "cannot hold");

        let out = run(&dir, &text, &limits, &preview);
        assert_eq!(out.status.code(), Some(0), "{engine}: {out:?}");
        let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(preview["backend"], engine[2..]);
        assert_eq!(
            preview["files"],
            json!({"directories":1,"max_reads":1,"max_bytes":5})
        );
    }
}
