//! `build --target native --dev`: refusals, and the executable it publishes.

use crate::temp_dir::TempDir;
use std::path::Path;
use std::process::{Command, Output};

fn source(edit: u32) -> String {
    format!(
        "module bench.call;\n\n\
         @id(\"bench.combine\")\nfn combine(left: i64, right: i64) -> i64\n{{\n    left + right\n}}\n\n\
         @id(\"app.main\")\nfn main() -> i64\n{{\n    println(\"{{}}\", combine({edit}, 1000));\n    0\n}}\n"
    )
}

fn build(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(root)
        .arg("build")
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn incompatible_dev_builds_are_refused_before_any_output() {
    let root = TempDir::new_canonical("dev-build-refusals");
    std::fs::write(root.join("app.spx"), source(1)).unwrap();
    for arguments in [
        &["app.spx", "--target", "web"][..],
        &["app.spx", "--target", "wasm"],
        &["app.spx", "--target", "wasm", "--certify"],
        &["app.spx", "--target", "web", "--export", "bench.combine"],
        &[
            "app.spx",
            "--target",
            "native-callable",
            "--function",
            "bench.combine",
        ],
        &["app.spx", "--profile", "byte-partition-v1"],
        &["semaprax.toml", "--target", "native"],
    ] {
        let mut arguments = arguments.to_vec();
        arguments.extend(["--dev", "-o", "out"]);
        let refused = build(&root, &arguments);
        assert_eq!(refused.status.code(), Some(2), "{arguments:?} {refused:?}");
        assert!(refused.stdout.is_empty());
        let message = String::from_utf8(refused.stderr).unwrap();
        assert!(
            message.contains("--dev requires one source file and --target native"),
            "{arguments:?}: {message}"
        );
        assert!(!root.join("out").exists());
    }
}

#[test]
fn a_dev_build_runs_each_edit_and_keeps_the_fresh_output_rule() {
    let root = TempDir::new_canonical("dev-build-edits");
    for edit in [1, 2] {
        std::fs::write(root.join("app.spx"), source(edit)).unwrap();
        let name = format!("app-{edit}{}", std::env::consts::EXE_SUFFIX);
        let arguments = [
            "app.spx", "--target", "native", "--dev", "--json", "-o", &name,
        ];
        let built = build(&root, &arguments);
        assert!(built.status.success(), "{built:?}");
        let report: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
        assert_eq!(report["target"], "native");
        assert_eq!(report["product"], "native development executable");
        let run = Command::new(root.join(&name)).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        let printed = String::from_utf8(run.stdout).unwrap();
        assert_eq!(printed.lines().next(), Some(&*(edit + 1000).to_string()));

        let published = std::fs::read(root.join(&name)).unwrap();
        let again = build(&root, &arguments);
        assert_eq!(again.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&again.stdout).contains("SPX-I307"));
        assert_eq!(std::fs::read(root.join(&name)).unwrap(), published);
    }
}

/// A `clang` that records its arguments and its C, then runs the real one.
#[cfg(unix)]
#[test]
fn only_a_dev_build_changes_the_optimization_level() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = TempDir::new_canonical("dev-build-flags");
    let path = std::env::var_os("PATH").unwrap();
    let clang = std::env::split_paths(&path)
        .map(|directory| directory.join("clang"))
        .find(|candidate| candidate.is_file())
        .expect("clang on PATH");
    let tools = root.join("tools");
    std::fs::create_dir(&tools).unwrap();
    let shim = tools.join("clang");
    std::fs::write(
        &shim,
        "#!/bin/sh\n\
         printf '%s\\n' \"$@\" > \"$RECORD.args\"\n\
         for part in \"$@\"; do\n\
         case \"$part\" in *.c) cp \"$part\" \"$RECORD.c\" ;; esac\n\
         done\n\
         exec \"$REAL_CLANG\" \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    let search =
        std::env::join_paths(std::iter::once(tools).chain(std::env::split_paths(&path))).unwrap();
    std::fs::write(
        root.join("app.spx"),
        "module bench.line;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    println(\"edit\");\n    0\n}\n",
    )
    .unwrap();

    let record = |name: &str, extra: &[&str]| {
        let built = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&*root)
            .env("PATH", &search)
            .env("REAL_CLANG", &clang)
            .env("RECORD", root.join(name))
            .args(["build", "app.spx", "--target", "native", "-o", name])
            .args(extra)
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        let run = Command::new(root.join(name)).output().unwrap();
        let arguments = std::fs::read_to_string(root.join(format!("{name}.args"))).unwrap();
        let levels = arguments
            .lines()
            .filter(|argument| argument.starts_with("-O"))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let c_source = std::fs::read(root.join(format!("{name}.c"))).unwrap();
        (levels, c_source.len(), run)
    };
    let (levels, compact, ordinary) = record("ordinary", &[]);
    assert_eq!(levels, ["-O2"]);
    let (levels, whole, dev) = record("dev", &["--dev"]);
    assert_eq!(levels, ["-O0"]);
    assert!(compact < whole, "a dev build skips the compaction walk");
    assert_eq!(dev.status.code(), ordinary.status.code());
    assert_eq!(dev.stdout, ordinary.stdout);
    assert_eq!(dev.stderr, ordinary.stderr);
}
