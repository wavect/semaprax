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

fn calculator(root: &TestRoot) -> std::path::PathBuf {
    let src = root.0.join("src");
    fs::create_dir(&src).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/calculator-project");
    let manifest = root.0.join("semaprax.toml");
    fs::copy(example.join("semaprax.toml"), &manifest).unwrap();
    for file in ["app.spx", "core.spx", "tests.spx"] {
        fs::copy(example.join("src").join(file), src.join(file)).unwrap();
    }

    manifest
}

#[test]
fn project_preview_authenticates_the_linked_calculator_without_tools() {
    let root = TestRoot::new();
    let manifest = calculator(&root);
    let src = root.0.join("src");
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

fn call_plan(manifest: &Path) -> Value {
    let bytes = success(manifest, &["--call-plan"]);
    assert_eq!(bytes, success(manifest, &["--call-plan"]));
    let plan: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(bytes, format!("{plan}\n"));
    assert_eq!(plan["schema"], "semaprax.native-rust-sdk-call-plan.v1");
    assert_eq!(plan["crossing_limit"], 4096);
    let preview: Value = serde_json::from_str(&success(manifest, &["--json"])).unwrap();
    for key in [
        "module",
        "project_revision",
        "workspace_revision",
        "subject_digest",
        "descriptor_digest",
        "target_triple",
        "capabilities",
    ] {
        assert!(!preview[key].is_null(), "{key}");
        assert_eq!(plan[key], preview[key], "{key}");
    }
    for key in ["exports", "imports"] {
        let expected = preview[key].as_array().unwrap();
        let actual = plan[key].as_array().unwrap();
        assert_eq!(actual.len(), expected.len());
        for (row, signature) in actual.iter().zip(expected) {
            assert_eq!(row["id"], signature["id"]);
        }
    }
    plan
}

#[test]
fn project_call_plan_binds_linked_names_positions_and_crossings_without_tools() {
    let root = TestRoot::new();
    let manifest = calculator(&root);
    let plan = call_plan(&manifest);
    assert_eq!(plan["imports"], json!([]));
    let exports = plan["exports"].as_array().unwrap();
    assert_eq!(exports.len(), 6);
    assert!(exports.iter().all(|row| row["crossings_upper"] == 1));
    let divide = &exports[1];
    assert_eq!(divide["id"], "calculator.divide");
    assert_eq!(divide["result"], "i64");
    let pair = |first: &str, second: &str| {
        json!([
            {"rust":"arg_0", "source":first, "type":"i64"},
            {"rust":"arg_1", "source":second, "type":"i64"},
        ])
    };
    assert_eq!(divide["parameters"], pair("left", "right"));

    let core = root.0.join("src/core.spx");
    let original = fs::read_to_string(&core).unwrap();
    let swapped = original.replace(
        "fn divide(left: i64, right: i64)",
        "fn divide(right: i64, left: i64)",
    );
    assert_ne!(swapped, original);
    fs::write(&core, swapped).unwrap();
    let revised = call_plan(&manifest);
    assert_eq!(revised["exports"][1]["parameters"], pair("right", "left"));
    assert_ne!(revised["project_revision"], plan["project_revision"]);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(root.0.join("src")).unwrap().count(), 3);

    let callback = TestRoot::new();
    let manifest = callback_project(&callback);
    let effectful = call_plan(&manifest);
    assert_eq!(effectful["capabilities"], json!(["host.adjust"]));
    let apply = &effectful["exports"][0];
    assert_eq!(apply["id"], "callback.apply");
    assert_eq!(apply["parameters"], pair("left", "right"));
    assert_eq!(apply["crossings_upper"], 2);
    let import = &effectful["imports"][0];
    assert_eq!(import["id"], "callback.host.adjust");
    assert_eq!(
        import["parameters"],
        json!([{"rust":"arg_0","source":"value","type":"i64"}])
    );
    assert_eq!(import["result"], "i64");
    assert_eq!(import["failure_domain"], "callback.host.v1");
    assert_eq!(fs::read_dir(&callback.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(callback.0.join("src")).unwrap().count(), 2);
}

#[test]
fn project_call_plan_rejects_conflicting_modes_builds_and_unsupported_profiles() {
    let root = TestRoot::new();
    let manifest = root.0.join("semaprax.toml");
    for flags in [
        ["--call-plan", "--call-plan"],
        ["--call-plan", "--json"],
        ["--json", "--call-plan"],
        ["--rust-host", "--call-plan"],
        ["--call-plan", "--rust-host"],
    ] {
        let output = preview(&manifest, &flags);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "SPX-B112: invalid Native Rust SDK preview-project options\n"
        );
    }
    let output = binary()
        .args(["project", "--manifest-path"])
        .arg(&manifest)
        .arg("--output")
        .arg(root.0.join("out"))
        .arg("--call-plan")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).starts_with("SPX-B112:"));
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);

    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/collection-record-order/semaprax.toml");
    let output = preview(&fs::canonicalize(example).unwrap(), &["--call-plan"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(stderr(&output),
        "SPX-J114: a Project with profile `language-command-io.collection-record.v1` has no standalone Native Rust SDK; use `semaprax build --target rust`\n");
}

fn callback_project(callback: &TestRoot) -> std::path::PathBuf {
    let manifest = callback.0.join("semaprax.toml");
    fs::create_dir(callback.0.join("src")).unwrap();
    fs::write(&manifest, super::CALLBACK_MANIFEST).unwrap();
    for (name, source) in [
        ("src/app.spx", super::CALLBACK_APP),
        ("src/tests.spx", super::CALLBACK_TESTS),
    ] {
        let program = semaprax::parse(source, Path::new(name)).unwrap();
        fs::write(callback.0.join(name), semaprax::format::canonical(&program)).unwrap();
    }
    manifest
}

#[test]
fn project_preview_rust_callbacks_require_friendly_imports_without_tools() {
    let callback = TestRoot::new();
    let manifest = callback_project(&callback);
    let bytes = success(&manifest, &["--rust-callbacks"]);
    assert_eq!(bytes, success(&manifest, &["--rust-callbacks"]));
    assert_eq!(
        bytes,
        r#"use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdkImportResult, NativeRustSdkImports};

pub fn callbacks() -> impl NativeRustSdkImports {
    Callbacks {
        adjust: |arg_0: i64| -> NativeRustSdkImportResult<i64> {
            let _ = arg_0;
            NativeRustSdkImportResult::HostFailure
        },
    }
}
"#
    );
    for mode in ["--rust-callbacks", "--rust-host", "--json", "--call-plan"] {
        let output = preview(&manifest, &["--rust-callbacks", mode]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "SPX-B112: invalid Native Rust SDK preview-project options\n"
        );
    }
    let build = binary()
        .args(["project", "--manifest-path"])
        .arg(&manifest)
        .arg("--output")
        .arg(callback.0.join("out"))
        .arg("--rust-callbacks")
        .output()
        .unwrap();
    assert_eq!(build.status.code(), Some(2));
    assert!(build.stdout.is_empty());
    assert!(stderr(&build).starts_with("SPX-B112:"));
    assert_eq!(fs::read_dir(&callback.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(callback.0.join("src")).unwrap().count(), 2);

    let pure = TestRoot::new();
    let unavailable = preview(&calculator(&pure), &["--rust-callbacks"]);
    assert_eq!(unavailable.status.code(), Some(1));
    assert!(unavailable.stdout.is_empty());
    assert_eq!(stderr(&unavailable), "SPX-B112: --rust-callbacks requires imports with usable, unique Rust field names. Use --rust-host\n");
}

#[test]
fn project_preview_rust_state_borrows_short_and_qualified_callbacks_without_tools() {
    let callback = TestRoot::new();
    let manifest = callback_project(&callback);
    let expected = r#"use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdkImportResult, NativeRustSdkImports};

#[derive(Default)]
pub struct State {}

pub fn callbacks(state: &mut State) -> impl NativeRustSdkImports + '_ {
    Callbacks {
        adjust: |state: &mut State, arg_0: i64| -> NativeRustSdkImportResult<i64> {
            let _ = state;
            let _ = arg_0;
            NativeRustSdkImportResult::HostFailure
        },
    }.with_state(state)
}
"#;
    assert_eq!(success(&manifest, &["--rust-state"]), expected);

    // Declare the zero-argument callback first. Both fields switch to their
    // encoded IDs in canonical order, independent of the source names.
    let offset = r#"@id("callback.other.adjust")
    import rust fn offset() -> i64 effects { host.adjust } failure infallible;"#;
    let app = super::CALLBACK_APP.replace("left + right", "left + right + offset()");
    let write = |source: String| {
        let path = Path::new("src/app.spx");
        let program = semaprax::parse(&source, path).unwrap();
        fs::write(callback.0.join(path), semaprax::format::canonical(&program)).unwrap();
    };
    let adjust = r#"@id("callback.host.adjust")"#;
    write(app.replace(adjust, &format!("{offset}\n    {adjust}")));
    let qualified = expected
        .replace("Callbacks", "QualifiedCallbacks")
        .replace("adjust:", "spx_callback_dot_host_dot_adjust:")
        .replace(
            "    }.with_state(state)",
            r#"        spx_callback_dot_other_dot_adjust: |state: &mut State| -> NativeRustSdkImportResult<i64> {
            let _ = state;
            NativeRustSdkImportResult::HostFailure
        },
    }.with_state(state)"#,
        );
    assert_eq!(success(&manifest, &["--rust-state"]), qualified);
    write(app.replacen(";\n}", &format!(";\n    {offset}\n}}"), 1));
    assert_eq!(success(&manifest, &["--rust-state"]), qualified);
    assert_eq!(fs::read_dir(&callback.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(callback.0.join("src")).unwrap().count(), 2);
}

#[test]
fn project_preview_rust_state_rejects_empty_conflicting_and_build_modes() {
    let pure = TestRoot::new();
    let manifest = calculator(&pure);
    let empty = preview(&manifest, &["--rust-state"]);
    assert_eq!(empty.status.code(), Some(1));
    assert!(empty.stdout.is_empty());
    assert_eq!(
        stderr(&empty),
        "SPX-B112: --rust-state requires at least one import\n"
    );
    refuse_project_callback_modes_and_builds(&pure, &manifest, "--rust-state");
}

fn refuse_project_callback_modes_and_builds(pure: &TestRoot, manifest: &Path, flag: &str) {
    for mode in [
        "--rust-api",
        "--rust-named",
        "--rust-state",
        "--rust-callbacks",
        "--rust-host",
        "--json",
        "--call-plan",
    ] {
        let output = preview(manifest, &[flag, mode]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "SPX-B112: invalid Native Rust SDK preview-project options\n"
        );
    }
    let output = pure.0.join("out");
    let build = binary()
        .env("PATH", "")
        .env_remove("CLANG")
        .env_remove("RUSTC")
        .env_remove("SEMAPRAX_ARCHIVER")
        .args(["project", "--manifest-path"])
        .arg(manifest)
        .arg("--output")
        .arg(&output)
        .arg(flag)
        .output()
        .unwrap();
    assert_eq!(build.status.code(), Some(2));
    assert!(build.stdout.is_empty());
    assert!(stderr(&build).starts_with("SPX-B112:"));
    assert!(!output.exists());
}

#[test]
fn named_template_project_binds_checked_imports_without_tools() {
    let callback = TestRoot::new();
    let manifest = callback_project(&callback);
    let text = success(&manifest, &["--rust-named"]);
    assert_eq!(success(&manifest, &["--rust-named"]), text);
    assert!(text.contains(concat!(
        "pub fn callbacks() -> impl NativeRustSdkImports {\n",
        "    Callbacks {\n",
        "        adjust: callback_args::adjust::bind(|args| -> NativeRustSdkImportResult<i64> {\n",
        "            let _: i64 = args.value;\n",
        "            NativeRustSdkImportResult::HostFailure\n",
        "        }),\n",
        "    }\n",
        "}\n"
    )));
    assert_eq!(fs::read_dir(&callback.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(callback.0.join("src")).unwrap().count(), 2);
}

#[test]
fn named_template_project_refuses_empty_hosts_conflicts_and_builds() {
    let pure = TestRoot::new();
    let manifest = calculator(&pure);
    let empty = preview(&manifest, &["--rust-named"]);
    assert_eq!(empty.status.code(), Some(1));
    assert!(empty.stdout.is_empty());
    assert_eq!(
        stderr(&empty),
        "SPX-B112: Project Native Rust SDK preview failed\n"
    );
    refuse_project_callback_modes_and_builds(&pure, &manifest, "--rust-named");
}

fn rust_api(manifest: &Path, module: &str, body: &str) -> String {
    let api: Value = serde_json::from_str(&success(manifest, &["--json"])).unwrap();
    let target = api["target_triple"].as_str().unwrap();
    let digest = api["descriptor_digest"].as_str().unwrap();
    assert_eq!(digest.strip_prefix("sha256:").unwrap().len(), 64);
    let text = success(manifest, &["--rust-api"]);
    assert_eq!(text, format!("Rust API {module} {target} {digest}\n{body}"));
    digest.to_owned()
}

#[test]
fn rust_api_project_binds_stable_export_order_to_the_linked_descriptor() {
    let root = TestRoot::new();
    let manifest = calculator(&root);
    let body = concat!(
        "capabilities []\n",
        "export calculator.add named::add {left:i64, right:i64} -> i64 batch::add crossings<=1 fresh<=4096\n",
        "export calculator.divide named::divide {left:i64, right:i64} -> i64 batch::divide crossings<=1 fresh<=4096\n",
        "export calculator.is-negative named::spx_calculator_dot_is_hyphen_negative {value:i64} -> bool batch::spx_calculator_dot_is_hyphen_negative crossings<=1 fresh<=4096\n",
        "export calculator.multiply named::multiply {left:i64, right:i64} -> i64 batch::multiply crossings<=1 fresh<=4096\n",
        "export calculator.not named::not {value:bool} -> bool batch::not crossings<=1 fresh<=4096\n",
        "export calculator.subtract named::subtract {left:i64, right:i64} -> i64 batch::subtract crossings<=1 fresh<=4096\n",
    );
    let digest = rust_api(&manifest, "calculator.app", body);
    let core = root.0.join("src/core.spx");
    let original = fs::read_to_string(&core).unwrap();
    fs::write(&core, original.replace("left + right", "right + left")).unwrap();
    assert_ne!(digest, rust_api(&manifest, "calculator.app", body));
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(root.0.join("src")).unwrap().count(), 3);
}

#[test]
fn rust_api_project_uses_generated_fields_and_qualifies_colliding_tails() {
    let root = TestRoot::new();
    let manifest = callback_project(&root);
    rust_api(
        &manifest,
        "callback.app",
        concat!(
            "capabilities [host.adjust]\n",
            "export callback.apply named::apply {left:i64, right:i64} -> i64 batch::apply crossings<=2 fresh<=2048\n",
            "import callback.host.adjust Callbacks.adjust callback_args::adjust {value:i64} -> i64 failure=status(callback.host.v1)\n",
        ),
    );
    let app = root.0.join("src/app.spx");
    let source = super::CALLBACK_APP
        .replace("callback.host.adjust", "callback.host.apply")
        .replace("value: i64", "raw: i64")
        .replace("left", "dyn");
    let program = semaprax::parse(&source, &app).unwrap();
    fs::write(&app, semaprax::format::canonical(&program)).unwrap();
    rust_api(
        &manifest,
        "callback.app",
        concat!(
            "capabilities [host.adjust]\n",
            "export callback.apply named::spx_callback_dot_apply {spx_64796e:i64, right:i64} -> i64 batch::spx_callback_dot_apply crossings<=2 fresh<=2048\n",
            "import callback.host.apply QualifiedCallbacks.spx_callback_dot_host_dot_apply callback_args::spx_callback_dot_host_dot_apply {spx_726177:i64} -> i64 failure=status(callback.host.v1)\n",
        ),
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    assert_eq!(fs::read_dir(root.0.join("src")).unwrap().count(), 2);
}

#[test]
fn rust_api_project_rejects_duplicate_conflicting_and_build_modes() {
    let root = TestRoot::new();
    let manifest = calculator(&root);
    refuse_project_callback_modes_and_builds(&root, &manifest, "--rust-api");
}
