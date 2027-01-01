//! Executable evidence for `semaprax package command`: only an exact, granted
//! declaration installs, and a refusal leaves the destination as it was.
//! Requires `clang`, like every native build.

use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const STDOUT: &str = "process.stdout.write";
const ENTRY: &str = "vendor.hello.main";

struct Root(PathBuf);

impl Root {
    fn new(label: &str) -> Self {
        let path = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("semaprax-{label}-{}", std::process::id()));
        private(&path);
        Self(path)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn private(path: &Path) {
    fs::DirBuilder::new().mode(0o700).create(path).unwrap();
}

fn cli(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .current_dir(root)
        .output()
        .unwrap()
}

fn ok(root: &Path, arguments: &[&str]) -> Vec<u8> {
    let output = cli(root, arguments);
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn receipt(root: &Path, arguments: &[&str]) -> Value {
    serde_json::from_slice(&ok(root, arguments)).unwrap()
}

fn refused(root: &Path, arguments: &[&str], reason: &str) {
    let output = cli(root, arguments);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "{arguments:?}: {stderr}");
    assert!(output.stdout.is_empty(), "{arguments:?}");
    assert!(
        stderr.contains("SPX-J126") && stderr.contains(reason),
        "{arguments:?}: {stderr}"
    );
}

fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn subject(root: &Path, source: &str, version: &str, output: &str) {
    fs::write(root.join("package.spx"), source).unwrap();
    let bytes = ok(
        root,
        &["package", "subject", "package.spx", "--version", version],
    );
    fs::write(root.join(output), bytes).unwrap();
}

fn hello(text: &str) -> String {
    format!(
        "module vendor.hello;\n\npermit {{ process.stdout.write }}\n\n@id(\"{ENTRY}\")\n\
         fn main() -> i64\n    uses {{ process.stdout.write }}\n{{\n    \
         println(\"{text}\");\n    0\n}}\n"
    )
}

fn declare(root: &Path, file: &str, version: &str, revoked: bool) {
    let declaration = json!({
        "command": "hello", "package": "vendor.hello", "version": version,
        "entry": ENTRY, "targets": ["native64"], "capabilities": [STDOUT],
        "revoked": revoked,
    });
    fs::write(root.join(file), declaration.to_string()).unwrap();
}

/// Create a catalog and return its pin.
fn catalog(root: &Path, output: &str, inputs: &[&str]) -> String {
    let mut arguments = vec![
        "package",
        "catalog",
        "--out",
        output,
        "--issued",
        "1000",
        "--expires",
        "2000",
    ];
    arguments.extend(inputs);
    receipt(root, &arguments)["pin"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn place<'a>(
    verb: &'a str,
    coordinate: &'a str,
    grant: &[&'a str],
    source: &[&'a str],
) -> Vec<&'a str> {
    let mut arguments = vec!["package", "command", verb, "tools", coordinate, "hello"];
    arguments.extend(grant);
    arguments.extend(source);
    arguments
}

#[test]
fn package_command_lifecycle_is_explicit_and_fails_closed() {
    let held = Root::new("package-command");
    let root = held.0.as_path();
    subject(root, &hello("one"), "1.0.0", "one.json");
    subject(root, &hello("two"), "1.1.0", "two.json");
    declare(root, "one.command", "1.0.0", false);
    declare(root, "two.command", "1.1.0", false);
    declare(root, "revoked.command", "1.0.0", true);
    let pin = catalog(
        root,
        "live",
        &[
            "one.json",
            "two.json",
            "--command",
            "one.command",
            "--command",
            "two.command",
        ],
    );
    let revoked_pin = catalog(
        root,
        "revoking",
        &[
            "one.json",
            "two.json",
            "--command",
            "revoked.command",
            "--command",
            "two.command",
        ],
    );
    let live = ["--directory", "live", "--pin", &pin, "--at", "1500"];
    let revoking = [
        "--directory",
        "revoking",
        "--pin",
        &revoked_pin,
        "--at",
        "1500",
    ];
    let grant = [
        "--entry",
        ENTRY,
        "--target",
        "native64",
        "--allow-capability",
        STDOUT,
    ];

    let tools = root.join("tools");
    private(&tools);
    fs::write(tools.join("notes.txt"), "mine").unwrap();
    let untouched = names(&tools);

    // Each missing, surplus or different part of the grant is refused.
    for (coordinate, options, source, reason) in [
        (
            "vendor.hello@1.0.0",
            &grant[..4],
            &live,
            "requires --allow-capability",
        ),
        (
            "vendor.hello@1.0.0",
            &[
                "--entry",
                ENTRY,
                "--target",
                "native64",
                "--allow-capability",
                "fs.read",
                "--allow-capability",
                STDOUT,
            ][..],
            &live,
            "does not declare capability",
        ),
        (
            "vendor.hello@1.0.0",
            &[
                "--entry",
                "vendor.hello.other",
                "--target",
                "native64",
                "--allow-capability",
                STDOUT,
            ][..],
            &live,
            "not the declared command entry",
        ),
        (
            "vendor.hello@1.0.0",
            &[
                "--entry",
                ENTRY,
                "--target",
                "wasm32",
                "--allow-capability",
                STDOUT,
            ][..],
            &live,
            "target is not declared",
        ),
        (
            "vendor.hello@1.0.1",
            &grant[..],
            &live,
            "does not declare this command",
        ),
        ("vendor.hello@1.0.0", &grant[..], &revoking, "revoked"),
    ] {
        refused(root, &place("install", coordinate, options, source), reason);
        assert_eq!(names(&tools), untouched, "{reason}");
    }
    refused(
        root,
        &place("upgrade", "vendor.hello@1.1.0", &grant, &live),
        "nothing is installed",
    );

    // Clean install: one directory, no other write, and a working program.
    let install = place("install", "vendor.hello@1.0.0", &grant, &live);
    let first = receipt(root, &install);
    assert_eq!(first["status"], "installed");
    assert_eq!(first["capabilities"], json!([STDOUT]));
    assert_eq!(names(&tools), ["hello", "notes.txt"]);
    let directory = tools.join("hello");
    assert_eq!(names(&directory), ["hello", "receipt.json"]);
    let executable = directory.join("hello");
    assert_eq!(first["executable"], executable.to_str().unwrap());
    let run = || Command::new(&executable).output().unwrap();
    assert_eq!(run().stdout, b"one\n");

    // Collision with the installed command.
    refused(root, &install, "already exists");

    let inspect = ["package", "command", "inspect", "tools", "hello"];
    assert_eq!(receipt(root, &inspect)["revocation"], "unchecked");
    fs::set_permissions(&tools, fs::Permissions::from_mode(0o777)).unwrap();
    refused(root, &inspect, "output parent must be user-owned");
    fs::set_permissions(&tools, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o600)).unwrap();
    refused(root, &inspect, "unexpected mode");
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let receipt_path = directory.join("receipt.json");
    let saved = fs::read_to_string(&receipt_path).unwrap();
    let malformed = saved.replace("\"version\":\"1.0.0\"", "\"version\":\"01.0.0\"");
    assert_ne!(saved, malformed);
    fs::write(&receipt_path, malformed).unwrap();
    refused(root, &inspect, "invalid command receipt");
    fs::write(&receipt_path, saved).unwrap();
    let online: Vec<_> = inspect.iter().chain(&live).copied().collect();
    assert_eq!(receipt(root, &online)["revocation"], "listed");
    let online: Vec<_> = inspect.iter().chain(&revoking).copied().collect();
    refused(root, &online, "installed command is revoked");
    let wrong = format!("sha256:{}", "0".repeat(64));
    let pinned: Vec<_> = inspect
        .iter()
        .copied()
        .chain(["--receipt", &wrong])
        .collect();
    refused(root, &pinned, "differs from the expected digest");

    // An upgrade that stops in its build keeps the old command. The leftover of
    // a process that died is neither used nor deleted.
    let upgrade = place("upgrade", "vendor.hello@1.1.0", &grant, &revoking);
    let stopped = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(&upgrade)
        .current_dir(root)
        .env("PATH", root.join("no-compiler"))
        .output()
        .unwrap();
    assert!(!stopped.status.success() && stopped.stdout.is_empty());
    assert_eq!(names(&tools), ["hello", "notes.txt"]);
    assert_eq!(run().stdout, b"one\n");
    private(&tools.join(".semaprax-stage-dead"));

    // Changed bytes are never replaced, reported as verified or deleted.
    let original = fs::read(&executable).unwrap();
    let mut changed = original.clone();
    changed.push(0);
    fs::write(&executable, &changed).unwrap();
    let remove = ["package", "command", "remove", "tools", "hello"];
    for arguments in [&inspect[..], &upgrade[..], &remove[..]] {
        refused(root, arguments, "differs from its receipt");
    }
    assert_eq!(fs::read(&executable).unwrap(), changed);
    fs::write(&executable, &original).unwrap();

    // The installed 1.0.0 is revoked here, and 1.1.0 is the way out.
    let second = receipt(root, &upgrade);
    assert_eq!(second["status"], "upgraded");
    assert!(second.get("displaced").is_none());
    assert_eq!(run().stdout, b"two\n");
    assert_eq!(
        names(&tools),
        [".semaprax-stage-dead", "hello", "notes.txt"]
    );
    refused(
        root,
        &place("upgrade", "vendor.hello@1.0.0", &grant, &live),
        "newer package version",
    );

    // Removal takes its two files and keeps everything else.
    fs::write(directory.join("config.txt"), "mine too").unwrap();
    let removed = receipt(root, &remove);
    assert_eq!(removed["unrelated_files_kept"], true);
    assert_eq!(names(&directory), ["config.txt"]);
    assert_eq!(fs::read(tools.join("notes.txt")).unwrap(), b"mine");

    // Collision with a file that no command owns.
    refused(root, &install, "already exists");
    assert_eq!(names(&directory), ["config.txt"]);
}

#[test]
fn package_command_declaration_must_match_the_verified_source() {
    let held = Root::new("package-command-declaration");
    let root = held.0.as_path();
    subject(root, &hello("one"), "1.0.0", "one.json");
    for (field, value, reason) in [
        ("entry", json!("vendor.hello.helper"), "explicit identity"),
        ("capabilities", json!([]), "differ from the package permits"),
        ("version", json!("2.0.0"), "unmatched command declaration"),
        (
            "command",
            json!("../hello"),
            "unmatched command declaration",
        ),
        ("postinstall", json!("run"), "invalid command declaration"),
    ] {
        declare(root, "bad.command", "1.0.0", false);
        let mut declaration: Value =
            serde_json::from_slice(&fs::read(root.join("bad.command")).unwrap()).unwrap();
        declaration[field] = value;
        fs::write(root.join("bad.command"), declaration.to_string()).unwrap();
        refused(
            root,
            &[
                "package",
                "catalog",
                "--out",
                "bad",
                "--issued",
                "1000",
                "--expires",
                "2000",
                "one.json",
                "--command",
                "bad.command",
            ],
            reason,
        );
        assert!(!root.join("bad").exists(), "{field}");
    }
}

#[test]
fn package_command_is_not_created_by_library_resolution() {
    let held = Root::new("package-command-library");
    let root = held.0.as_path();
    subject(
        root,
        "module vendor.math;\n@id(\"vendor.math.value\") fn value()->i64 { 42 }\n\
         @id(\"vendor.math.main\") fn main()->i64 { 0 }\n",
        "1.0.0",
        "math.json",
    );
    let declaration = json!({
        "command": "math", "package": "vendor.math", "version": "1.0.0",
        "entry": "vendor.math.main", "targets": ["native64"], "capabilities": [],
    });
    fs::write(root.join("math.command"), declaration.to_string()).unwrap();
    let pin = catalog(root, "live", &["math.json", "--command", "math.command"]);

    fs::create_dir_all(root.join("consumer/src")).unwrap();
    fs::write(
        root.join("consumer/semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n\n\
         [modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\n\
         tests = [\"consumer.tests\"]\n\n[exports]\nweb = [\"consumer.main\"]\n\n\
         [dependencies]\nvendor.math = \"^1.0.0\"\n",
    )
    .unwrap();
    for (file, source) in [
        (
            "consumer/src/app.spx",
            "module consumer.app;\nuse function @id(\"vendor.math.value\") from vendor.math as value;\n\
             @id(\"consumer.main\") fn main()->i64 { value() }\n",
        ),
        (
            "consumer/src/tests.spx",
            "module consumer.tests;\n@id(\"consumer.tests.main\") fn main()->i64 { 0 }\n",
        ),
    ] {
        fs::write(root.join(file), source).unwrap();
        ok(root, &["fmt", file]);
    }
    ok(
        root,
        &[
            "package",
            "install",
            "consumer",
            "vendor.math@1.0.0",
            "--out",
            "ready",
            "--directory",
            "live",
            "--pin",
            &pin,
            "--at",
            "1500",
        ],
    );
    assert_eq!(
        names(&root.join("ready")),
        ["semaprax.lock", "semaprax.toml", "src", "vendor"]
    );
    let mut pending = vec![root.join("ready")];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                pending.push(path);
            } else {
                assert_eq!(metadata.permissions().mode() & 0o111, 0, "{path:?}");
            }
        }
    }
}
