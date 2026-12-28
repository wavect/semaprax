use super::{binary, fs, invoke, stderr, Output, Path, TestRoot};
use serde_json::{json, Value};

fn preview(manifest: &Path, flags: &[&str]) -> Output {
    let dir = TestRoot::new();
    let mut command = binary();
    for tool in [
        "CLANG",
        "RUSTC",
        "SEMAPRAX_ARCHIVER",
        "SEMAPRAX_LINKER",
        "SEMAPRAX_VCTOOLS",
    ] {
        command.env_remove(tool);
    }
    let output = command
        .current_dir(&dir.0)
        .env("PATH", "")
        .args(["preview-project", "--manifest-path"])
        .arg(manifest)
        .args(flags)
        .output()
        .unwrap();
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    output
}

fn success(manifest: &Path, flags: &[&str]) -> String {
    let output = preview(manifest, flags);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

// Compare independently prepared previews with real Phase C output. Exercise
// this for both the linked, export-only calculator and a callback Project.
pub(super) fn assert_published(manifest: &Path, output: &Path, result: &Output) {
    let api: Value = serde_json::from_str(&success(manifest, &["--json"])).unwrap();
    let published: Value = serde_json::from_slice(&result.stdout).unwrap();
    for key in [
        "project_revision",
        "workspace_revision",
        "subject_digest",
        "target_triple",
    ] {
        assert_eq!(api[key], published[key], "{key}");
    }
    let package: Value =
        serde_json::from_slice(&fs::read(output.join("semaprax.native-rust-sdk.json")).unwrap())
            .unwrap();
    assert_eq!(
        api["descriptor_digest"],
        package["inner"]["descriptor_digest"]
    );
    let facade = fs::read_to_string(output.join("src/lib.rs")).unwrap();
    for direction in ["exports", "imports"] {
        let signatures = api[direction].as_array().unwrap();
        let declarations = package[direction].as_array().unwrap();
        assert_eq!(signatures.len(), declarations.len());
        for (signature, declaration) in signatures.iter().zip(declarations) {
            assert_eq!(signature["id"], declaration["id"]);
            assert!(facade.contains(signature["encoded"].as_str().unwrap()));
            for key in ["direct", "callback"] {
                if let Some(method) = signature[key].as_str() {
                    assert!(facade.contains(method), "{method}");
                }
            }
        }
    }
}

#[test]
fn project_preview_authenticates_the_linked_calculator_without_tools() {
    let root = TestRoot::new();
    let src = root.0.join("src");
    fs::create_dir(&src).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/calculator-project");
    let manifest = root.0.join("semaprax.toml");
    fs::copy(example.join("semaprax.toml"), &manifest).unwrap();
    for file in ["app.spx", "core.spx", "tests.spx"] {
        fs::copy(example.join("src").join(file), src.join(file)).unwrap();
    }

    let bytes = success(&manifest, &["--json"]);
    assert_eq!(bytes, success(&manifest, &["--json"]));
    let api: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(bytes, format!("{api}\n"));
    assert_eq!(api.as_object().unwrap().len(), 10);
    assert!(api.get("source_revision").is_none());
    assert_eq!(api["schema"], "semaprax.project-native-rust-sdk-preview.v1");
    assert_eq!(api["module"], "calculator.app");
    assert_eq!(api["capabilities"], json!([]));
    assert_eq!(api["imports"], json!([]));
    let ids = api["exports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|export| export["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "calculator.add",
            "calculator.divide",
            "calculator.is-negative",
            "calculator.multiply",
            "calculator.not",
            "calculator.subtract"
        ]
    );
    assert_eq!(api["exports"][0]["encoded"],
        "pub fn spx_calculator_dot_add(&mut self,arg_0: i64, arg_1: i64)->Result<i64,NativeRustSdkCallError>");
    let text = success(&manifest, &[]);
    let target = api["target_triple"].as_str().unwrap();
    assert!(!target.is_empty());
    assert!(text.starts_with(&format!("calculator.app ({target})\ncapabilities []\n")));
    for export in api["exports"].as_array().unwrap() {
        assert!(text.contains(export["encoded"].as_str().unwrap()));
    }
    assert_eq!(success(&manifest, &["--rust-host"]),
        "use semaprax_generated_native_rust_sdk::NativeRustSdkImports;\n\npub struct Host;\n\nimpl NativeRustSdkImports for Host {\n}\n");

    // Change only a linked dependency. Preserve the callable surface and
    // require every revision and both subject-bound digests to move.
    let core = src.join("core.spx");
    let original = fs::read_to_string(&core).unwrap();
    fs::write(&core, original.replace("left + right", "right + left")).unwrap();
    let changed: Value = serde_json::from_str(&success(&manifest, &["--json"])).unwrap();
    for key in [
        "project_revision",
        "workspace_revision",
        "subject_digest",
        "descriptor_digest",
    ] {
        let digest = api[key].as_str().unwrap();
        assert_eq!(digest.strip_prefix("sha256:").unwrap().len(), 64);
        assert!(text.contains(&format!("{key} {digest}\n")));
        assert_ne!(api[key], changed[key], "{key}");
    }
    for key in [
        "exports",
        "imports",
        "capabilities",
        "module",
        "target_triple",
    ] {
        assert_eq!(api[key], changed[key]);
    }
    fs::write(&core, original).unwrap();
    assert_eq!(success(&manifest, &["--json"]), bytes);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(&src).unwrap().count(), 3);
}

#[test]
fn project_preview_rejects_bad_manifests_profiles_and_modes_before_output() {
    let root = TestRoot::new();
    let manifest = root.0.join("semaprax.toml");
    for (contents, code) in [(None, "SPX-J102"), (Some("secret\n"), "SPX-J100")] {
        if let Some(contents) = contents {
            fs::write(&manifest, contents).unwrap();
        }
        let output = preview(&manifest, &["--json"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            format!("{code}: Project Native Rust SDK preview failed\n")
        );
    }
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/collection-record-order/semaprax.toml");
    let output = preview(&fs::canonicalize(example).unwrap(), &["--rust-host"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(stderr(&output),
        "SPX-J114: a Project with profile `language-command-io.collection-record.v1` has no standalone Native Rust SDK; use `semaprax build --target rust`\n");

    for flags in [
        vec!["--json", "--json"],
        vec!["--rust-host", "--rust-host"],
        vec!["--json", "--rust-host"],
        vec!["--rust-host", "--json"],
        vec!["--manifest-path", "again"],
        vec!["--output", "out"],
        vec!["--stdin"],
        vec!["--export", "calculator.add"],
        vec!["--selections", "index"],
    ] {
        let output = preview(&manifest, &flags);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "SPX-B112: invalid Native Rust SDK preview-project options\n"
        );
    }
    for args in [
        vec!["preview-project"],
        vec!["preview-project", "--manifest-path", "--json"],
    ] {
        let output = invoke(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}
