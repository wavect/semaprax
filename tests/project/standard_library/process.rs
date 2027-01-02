//! Source-authored argv/cursor composition through all three process engines.
use super::*;
use semaprax::hosted_interpreter::HostedEnvironmentCommandInput;
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::process_provider::{
    FixtureProcessProvider, FixtureProcessStep, ProcessOutput, ProcessRequest, ProcessTermination,
};
use std::process::Command;

#[test]
fn process_package_executes_all_functions_with_registered_request_shape() {
    if cfg!(windows) {
        return;
    }
    run_conformance();
}

pub(super) fn run_conformance() {
    let directory = crate::temp_dir::TempDir::new("standard-library-process-package");
    std::fs::create_dir_all(directory.join("src")).unwrap();
    for file in ["process.spx", "examples.spx", "tests.spx"] {
        let source = std::fs::read_to_string(root().join("std/process/src").join(file)).unwrap();
        let parsed = semaprax::parse(&source, file).unwrap();
        assert_eq!(semaprax::format::canonical(&parsed), source);
        std::fs::write(directory.join("src").join(file), source).unwrap();
    }
    let source = std::fs::read_to_string(root().join("std/process/semaprax.toml")).unwrap();
    let manifest = directory.join("semaprax.toml");
    for (command, bundled) in [
        ("std.process.examples.inspect", false),
        ("std.process.tests.conformance", false),
        ("std.process.tests.conformance", true),
    ] {
        let mut selected = source.replace("std.process.examples.inspect", command);
        if bundled {
            selected = selected
                .replace("name = \"std-process\"", "name = \"std-process-consumer\"")
                .replace("\"src/process.spx\", ", "")
                .replace("std.io =", "std.process =");
        }
        std::fs::write(&manifest, selected).unwrap();
        project::with_authenticated_project(&manifest, |snapshot| {
            for _ in 0..2 {
                let argv = [2, 0, 0, 0, 1, 0, 0, 0, 255, 0, 0, 0, 0];
                let request =
                    ProcessRequest::from_wire(7, &argv, argv.len(), b"B", 1, 100, 2, 2).unwrap();
                let output = ProcessOutput {
                    termination: ProcessTermination::Exited(u32::MAX),
                    stdout: b"A".to_vec(),
                    stderr: b"!".to_vec(),
                };
                let mut provider = FixtureProcessProvider::new([FixtureProcessStep {
                    request,
                    response: Ok(output),
                }]);
                let result = snapshot.execute_process_command(
                    &HostedEnvironmentCommandInput::default(),
                    &mut provider,
                    1_000_000,
                )?;
                assert!(
                    matches!(
                        result.evaluation.outcome,
                        CommandEvaluationOutcome::ReturnedBool(true)
                    ),
                    "{command}: {result:?}"
                );
                assert!(result.stdout.is_empty() && result.stderr.is_empty());
                assert_eq!(provider.remaining(), 0);
                assert_eq!(provider.settlements(), 1);
            }
            if bundled {
                for id in [
                    "std.process.classify",
                    "std.process.completion.nonzero.code",
                    "std.process.completion.signalled.number",
                ] {
                    assert!(snapshot.semantic_graph().contains(id), "missing {id}");
                }
            }
            let revision = snapshot.retain_revision();
            let wasm = directory.join("process.wasm");
            std::fs::write(&wasm, revision.process_wasm_module()?).unwrap();
            let script = directory.join("process.mjs");
            let symbol = format!(
                "spx_data_{}",
                command
                    .bytes()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            );
            let js = format!(
                "{}\n{}",
                include_str!("../../useful_data/environment_provider_fixture.mjs"),
                include_str!("process_fixture.mjs").replace("COMMAND_SYMBOL", &symbol)
            );
            std::fs::write(&script, js).unwrap();
            let output = Command::new("node")
                .arg(&script)
                .arg(&wasm)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{command}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let c = revision.process_c_source()?;
            for optimization in ["-O0", "-O2"] {
                super::compile_and_run_c(
                    &format!("{c}\n{}", include_str!("process_fixture.c")),
                    &directory,
                    optimization,
                    "",
                );
            }
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn checked_process_package_distinguishes_exit_signal_and_expiry() {
    let directory = crate::temp_dir::TempDir::new("standard-library-checked-process");
    std::fs::create_dir_all(directory.join("src")).unwrap();
    // Use the bundled dependency to check the published type and function IDs.
    for file in ["examples.spx", "tests.spx"] {
        std::fs::copy(
            root().join("std/process/src").join(file),
            directory.join("src").join(file),
        )
        .unwrap();
    }
    let source = std::fs::read_to_string(root().join("std/process/semaprax.toml"))
        .unwrap()
        .replace("std.process.examples.inspect", "std.process.tests.checked")
        .replace(
            "name = \"std-process\"",
            "name = \"checked-process-consumer\"",
        )
        .replace("\"src/process.spx\", ", "")
        .replace("std.io =", "std.process =");
    let manifest = directory.join("semaprax.toml");
    std::fs::write(&manifest, source).unwrap();
    project::with_authenticated_project(&manifest, |snapshot| {
        let completed = |termination| {
            Ok(ProcessOutput {
                termination,
                stdout: vec![65],
                stderr: vec![33],
            })
        };
        for (response, matched, settlements) in [
            (
                Err(semaprax::process_provider::ProcessFailure::TimedOut),
                true,
                2,
            ),
            (completed(ProcessTermination::Exited(0)), true, 1),
            (completed(ProcessTermination::Exited(7)), true, 1),
            (completed(ProcessTermination::Exited(9)), false, 1),
            (completed(ProcessTermination::Signalled(9)), true, 1),
            (completed(ProcessTermination::Signalled(7)), false, 1),
        ] {
            let request = ProcessRequest::from_wire(7, &[0; 4], 4, &[], 0, 100, 2, 2).unwrap();
            let mut provider =
                FixtureProcessProvider::new([FixtureProcessStep { request, response }]);
            let result =
                snapshot.execute_process_command(&Default::default(), &mut provider, 1_000_000)?;
            assert!(
                matches!(result.evaluation.outcome,
                    CommandEvaluationOutcome::ReturnedBool(value) if value == matched),
                "{result:?}"
            );
            assert_eq!(provider.remaining(), 0);
            assert_eq!(provider.settlements(), settlements);
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn borrowed_owned_record_variant_import_requires_exact_copy_result() {
    let directory = crate::temp_dir::TempDir::new("process-variant-import-refusals");
    std::fs::create_dir_all(directory.join("src")).unwrap();
    let manifest = directory.join("semaprax.toml");
    std::fs::write(
        &manifest,
        r#"schema = "semaprax.manifest.v1"

[package]
name = "process-variant-import-refusals"
version = "1.0.0"
profile = "owned-data-api.v1"

[modules]
entry = "refusal.app"
sources = ["src/app.spx", "src/other.spx", "src/provider.spx", "src/tests.spx"]
tests = ["refusal.tests"]

[exports]
web = []
"#,
    )
    .unwrap();
    let write = |file: &str, source: &str| {
        let parsed = semaprax::parse(source, file).unwrap();
        std::fs::write(
            directory.join("src").join(file),
            semaprax::format::canonical(&parsed),
        )
        .unwrap();
    };
    write(
        "other.spx",
        r#"module refusal.other;
@id("refusal.other.completion") variant Completion { @id("refusal.other.completion.done") Done, }
@id("refusal.other.main") fn other() -> i64 { 0 }
"#,
    );
    write(
        "tests.spx",
        r#"module refusal.tests;
@id("refusal.tests.main") fn main() -> i64 { 0 }
"#,
    );
    let provider = r#"module refusal.provider;
@id("refusal.output") record Output { @id("refusal.output.data") data: Bytes, }
@id("refusal.completion") variant Completion {
    @id("refusal.completion.nonzero") Nonzero { @id("refusal.completion.nonzero.code") code: usize, },
    @id("refusal.completion.success") Success,
}
@id("refusal.classify") fn classify(output: borrow Output) -> Completion {
    Completion::Nonzero { code: 1usize }
}
"#;
    let app = r#"module refusal.app;
use type @id("refusal.output") from refusal.provider as Output;
IMPORT
use function @id("refusal.classify") from refusal.provider as classify;
@id("refusal.main") fn main() -> i64 { 0 }
"#;
    let exact = r#"use type @id("refusal.completion") from refusal.provider as Completion;"#;
    let unrelated = r#"use type @id("refusal.other.completion") from refusal.other as Completion;"#;
    write("provider.spx", provider);
    write("app.spx", &app.replace("IMPORT", exact));
    project::with_authenticated_project(&manifest, |_| Ok(())).expect("exact borrowed observer");
    let owned = provider
        .replace("code: usize", "code: Bytes")
        .replace("code: 1usize", "code: bytes_zeroed(1usize)");
    let borrowed = provider
        .replace("code: usize", "code: str")
        .replace("code: 1usize", r#"code: "borrowed""#);
    for (label, import, source) in [
        ("missing", "", provider),
        ("unrelated", unrelated, provider),
        ("owned payload", exact, owned.as_str()),
        ("borrowed payload", exact, borrowed.as_str()),
    ] {
        write("provider.spx", source);
        write("app.spx", &app.replace("IMPORT", import));
        let errors = project::with_authenticated_project(&manifest, |_| Ok(())).unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == "SPX-G172"),
            "{label}: {errors:?}"
        );
    }
}
