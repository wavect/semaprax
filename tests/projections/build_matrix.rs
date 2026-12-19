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

#[test]
fn targets_follow_checked_revisions_and_matrix_without_building() {
    let root = calculator("target-catalog");
    let list = ["check", ".", "--targets"];
    let initial = invoke(&root, &list, 0);
    assert_eq!(initial["scope"], "manifest_only");
    assert!(initial["matrix"].is_null());
    assert_eq!(initial["targets"].as_object().unwrap().len(), 5);
    assert_eq!(
        initial["targets"]["native"],
        serde_json::json!(["native64", null])
    );
    assert_eq!(initial["default"], "web");
    assert_eq!(
        initial,
        invoke(&root, &["check", "semaprax.toml", "--targets"], 0)
    );
    restrict(&root, r#""native64""#);
    let manifest = std::fs::read(root.join("semaprax.toml")).unwrap();
    let result = invoke(&root, &list, 0);
    assert_ne!(initial["revision"], result["revision"]);
    assert_eq!(
        result["revision"],
        invoke(&root, &["check", ".", "--json"], 0)["revision"]
    );
    for name in ["web", "wasm", "npm", "oci"] {
        let focused = invoke(&root, &["check", ".", "--targets", "--target", name], 1);
        assert_eq!(focused["targets"].as_object().unwrap().len(), 1);
        assert_eq!(focused["revision"], result["revision"]);
        assert_eq!(focused["targets"][name], result["targets"][name]);
        assert_eq!(
            result["targets"][name],
            serde_json::json!(["wasm32", "SPX-J122"])
        );
    }
    assert_eq!(std::fs::read(root.join("semaprax.toml")).unwrap(), manifest);
    assert!(!root.join("calculator-web").exists());
    let file = root.join("src/app.spx");
    let old = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("// new revision\n{old}")).unwrap();
    assert_ne!(invoke(&root, &list, 0)["revision"], result["revision"]);
    std::fs::write(&file, "module bad; π").unwrap();
    let failure = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&*root)
        .args(list)
        .output()
        .unwrap();
    assert_eq!(failure.status.code(), Some(1));
    let out = String::from_utf8(failure.stdout).unwrap();
    assert!(out.contains("SPX-") && !out.contains("semaprax.project-targets.v1"));
}

#[test]
fn target_usage_cannot_select_a_private_target_or_source() {
    let root = calculator("target-usage");
    for args in [
        vec!["check", "src/app.spx", "--targets"],
        vec!["check", ".", "--targets", "--json"],
        vec!["check", ".", "--targets", "--target"],
        vec!["check", ".", "--targets", "--target", "unknown\noption"],
        vec!["check", ".", "--targets", "--target", "rust"],
        vec![
            "check",
            ".",
            "--targets",
            "--target",
            "native",
            "--target",
            "web",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&*root)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8(output.stderr)
            .unwrap()
            .contains("unknown\noption"));
    }
}
