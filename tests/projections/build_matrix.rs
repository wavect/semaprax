//! Cross-check the manifest family gate against actual public CLI routes.
use crate::calculator_project::calculator;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const TABLES: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "calculator"
version = "0.1.0"

[modules]
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["calculator.tests"]

[exports]
web = ["calculator.add", "calculator.divide", "calculator.is-negative", "calculator.multiply", "calculator.not", "calculator.subtract"]
"#;

fn restrict(root: &Path, matrix: &str) {
    std::fs::write(
        root.join("semaprax.toml"),
        format!("{TABLES}\n[targets]\nmatrix = [{matrix}]\n"),
    )
    .unwrap();
}

fn invoke(root: &Path, args: &[&str], status: i32) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(status), "{args:?} {result:?}");
    assert!(result.stderr.is_empty(), "{result:?}");
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn oci_carries_wasm_and_refusal_precedes_output_effects() {
    use semaprax::project::ProjectManifest;
    assert_eq!(
        ProjectManifest::build_target_family("rust"),
        Some("native64")
    );
    assert_eq!(ProjectManifest::build_target_family("other"), None);
    let root = calculator("oci-matrix");
    for (matrix, target) in [(r#""native64""#, "oci"), (r#""wasm32""#, "native")] {
        restrict(&root, matrix);
        let refusal = invoke(
            &root,
            &[
                "build",
                ".",
                "--target",
                target,
                "-o",
                "absent/out",
                "--json",
            ],
            1,
        );
        assert_eq!(refusal["code"], "SPX-J122");
        assert!(!root.join("absent").exists());
    }
    let built = invoke(
        &root,
        &["build", ".", "--target", "oci", "-o", "layout", "--json"],
        0,
    );
    assert_eq!(built["target"], "oci");
    assert!(root.join("layout/oci-layout").is_file());
    let blobs = std::fs::read_dir(root.join("layout/blobs/sha256")).unwrap();
    assert!(blobs
        .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
        .any(|bytes| bytes.starts_with(b"\0asm")));
}
