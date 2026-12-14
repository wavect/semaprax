//! Shared checks for the legacy loader's import boundary.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn temporary() -> PathBuf {
    crate::temp_dir::reserve_in(&std::env::temp_dir(), "legacy-web")
}

pub(super) fn assert_inventory(directory: &Path, names: &[&str]) {
    let mut observed = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    observed.sort();
    let mut expected = names.to_vec();
    expected.sort();
    assert_eq!(observed, expected);
}

pub(super) fn assert_missing(path: &Path) {
    assert_eq!(
        fs::symlink_metadata(path).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
}

pub(super) fn assert_rejected(program: &semaprax::ast::Program, root: &Path, code: &str) -> String {
    let missing = root.join("missing");
    let error = semaprax::wasm::build_web(program, &missing).unwrap_err();
    assert_eq!(error.code, code);
    assert_missing(&missing);
    assert_inventory(root, &[]);

    let existing = root.join("existing");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("sentinel"), b"foreign bytes").unwrap();
    let repeated = semaprax::wasm::build_web(program, &existing).unwrap_err();
    assert_eq!(repeated.code, code);
    assert_inventory(&existing, &["sentinel"]);
    assert_eq!(
        fs::read(existing.join("sentinel")).unwrap(),
        b"foreign bytes"
    );
    error.message.into_owned()
}

pub(super) fn assert_cli_rejected(input: &Path, root: &Path, code: &str, hints: &[&str]) {
    let missing = root.join("missing");
    for target in ["web", "wasm"] {
        let mut build = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        build
            .arg("build")
            .arg(input)
            .args(["--target", target, "-o"])
            .arg(&missing);
        let result = build.output().unwrap();
        assert!(!result.status.success());
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(stderr.contains(code), "{stderr}");
        for hint in hints {
            assert!(stderr.contains(hint), "{stderr}");
        }
        assert_missing(&missing);

        let result = build.arg("--json").output().unwrap();
        assert!(!result.status.success());
        let stdout = String::from_utf8(result.stdout).unwrap();
        let stderr = String::from_utf8(result.stderr).unwrap();
        let diagnostics = stdout
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert!(
            diagnostics.iter().all(|row| row["status"] != "built"),
            "{stdout}"
        );
        assert!(
            diagnostics
                .iter()
                .any(|row| row["code"] == code && row["severity"] == "error"),
            "{stdout}{stderr}"
        );
        assert_missing(&missing);
    }
}
