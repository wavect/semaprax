//! The committed v30 example bootstraps through the public CLI and ordinary files.
pub(super) use super::super::execute;
use super::*;

const EXPECTED: &[u8] = br#"{"locations":["NORTH","SOUTH"],"stock":[{"sku":"CRATE-1","quantity":7,"available":false},{"sku":"CRATE-2","quantity":4,"available":true}]}"#;

fn copy_example(source: &std::path::Path, destination: &std::path::Path) {
    std::fs::create_dir_all(destination.join("src")).unwrap();
    std::fs::create_dir_all(destination.join("fixtures")).unwrap();
    for path in [
        "semaprax.toml",
        "src/schema.spx",
        "src/app.spx",
        "src/app.command.spx",
        "src/tests.spx",
        "fixtures/request.json",
        "fixtures/malformed.json",
    ] {
        std::fs::copy(source.join(path), destination.join(path)).unwrap();
    }
}

pub(super) fn compile_native(
    source: &str,
    directory: &std::path::Path,
    optimization: &str,
) -> std::path::PathBuf {
    let suffix = optimization.trim_start_matches("-O");
    let source_path = directory.join(format!("owned-json-{suffix}.c"));
    let binary = directory.join(format!("owned-json-{suffix}"));
    std::fs::write(&source_path, source).unwrap();
    let output = Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", optimization])
        .arg(&source_path)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    binary
}

// Retain the original bytes independently of the repaired committed examples.
// The pure receive callee settles its owned input before publishing Outcome;
// decide is a later call and therefore cannot encode while that input is live.
pub(super) fn assert_original_stream_controls(root: &std::path::Path, original: &str) {
    let app = root.join("src/app.spx");
    let bootstrap = std::fs::read(&app).unwrap();
    std::fs::write(&app, original).unwrap();
    let errors =
        project::with_authenticated_project(&root.join("semaprax.toml"), |_| Ok(())).unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-G170"),
        "{errors:?}"
    );
    std::fs::write(&app, canonical(original)).unwrap();
    project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        super::super::builtin_calls::assert_normal_stream_join(snapshot.public_api_program());
        assert!(snapshot.semantic_graph().contains(".receive"));
        Ok(())
    })
    .unwrap();
    std::fs::write(app, bootstrap).unwrap();
}

#[test]
fn public_owned_json_command_bootstraps_and_runs_valid_and_malformed_stdin() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/owned-json-command-project");
    let root = crate::standard_library::temporary("owned-json-public-example");
    copy_example(&source, &root);
    let generated = root.join("src/schema.generated.spx");
    assert!(!generated.exists());
    let derive = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args([
            "json-codec",
            ".",
            "--source",
            "src/schema.spx",
            "--type",
            "warehouse.request",
            "--output",
            "src/schema.generated.spx",
            "--profile",
            "stream-owned-request.v1",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        derive.status.success(),
        "{}",
        String::from_utf8_lossy(&derive.stderr)
    );
    assert!(generated.is_file());
    let generated_source = std::fs::read_to_string(&generated).unwrap();
    assert_eq!(canonical(&generated_source), generated_source);
    project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        project::verify_json_codec_source_with_profile(
            &snapshot.retain_revision(),
            "src/schema.spx",
            "warehouse.request",
            &generated_source,
            project::JsonCodecProfile::StreamOwnedRequest,
        )
    })
    .unwrap();
    std::fs::copy(&generated, root.join("src/schema.spx")).unwrap();
    assert_original_stream_controls(
        &root,
        include_str!("owned-json-command-project-original.txt"),
    );
    std::fs::copy(root.join("src/app.command.spx"), root.join("src/app.spx")).unwrap();

    let c = project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        let revision = snapshot.retain_revision();
        assert!(revision
            .semantic_graph()
            .contains("warehouse.request.json.owned.decode"));
        // Builtins are typed expression authority, not compact cross-file edges.
        let (sorts, clone_loans, borrowed_clone_roots) =
            super::super::builtin_calls::operation_counts(
                snapshot.public_api_program(),
                "core.vec.sort-owned",
            );
        assert_eq!(sorts, 2, "String locations and owned Stock rows both sort");
        assert_eq!(clone_loans, 0);
        assert_eq!(borrowed_clone_roots, 0);
        codegen::emit_hir_c_with_stdin_stream_owned_data(
            snapshot.public_api_program(),
            "warehouse.command",
        )
        .map_err(|error| vec![error])
    })
    .unwrap();
    let valid = std::fs::read(root.join("fixtures/request.json")).unwrap();
    let malformed = std::fs::read(root.join("fixtures/malformed.json")).unwrap();
    for optimization in ["-O0", "-O2"] {
        let binary = compile_native(&c, &root, optimization);
        let output = execute(&binary, &valid);
        if output.status.code() != Some(0) {
            capture_native_failure(&root, optimization, &c, &output);
        }
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, EXPECTED);
        assert!(output.stderr.is_empty());

        let output = execute(&binary, &malformed);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());
    }
    std::fs::remove_dir_all(root).unwrap();
}

// Diagnostic artifacts have no compiler authority. Capture only a failed
// original invocation, preserving its generated C and current input sources.
fn capture_native_failure(
    root: &std::path::Path,
    optimization: &str,
    c: &str,
    output: &std::process::Output,
) {
    use sha2::Digest as _;
    let digest = |bytes: &[u8]| {
        sha2::Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let sources = ["src/app.spx", "src/schema.spx", "fixtures/request.json"]
        .into_iter()
        .map(|name| {
            let bytes = std::fs::read(root.join(name)).unwrap();
            (name.to_owned(), digest(&bytes))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let path = root.join("native-failure-capture.json");
    let value = serde_json::json!({
        "schema": "semaprax.test.native-failure-capture.v1",
        "build_source_subject": std::env::var("SEMAPRAX_DIAGNOSTIC_BUILD_HEAD").ok(),
        "generated_c": root.join(format!("owned-json-{}.c", optimization.trim_start_matches("-O"))),
        "generated_c_sha256": digest(c.as_bytes()),
        "optimization": optimization,
        "exit_code": output.status.code(),
        "stderr": String::from_utf8_lossy(&output.stderr),
        "stdout_sha256": digest(&output.stdout),
        "source_sha256": sources,
    });
    std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    eprintln!("native failure capture: {}", path.display());
}
