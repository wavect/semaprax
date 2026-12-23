//! `semaprax test` for tests that declare their inputs, in a Project or in a
//! single file, on the interpreter or as native or WebAssembly programs.
use super::*;
use cli::execution::{ExecutionOptions, NativeTestLimits};
use semaprax::declared_inputs::{self, DeclaredTest, TestOutcome, TestRun};
use semaprax::hir::ResolvedProgram;

/// Room for the report of a test: its output and files, two digits a byte.
const REPORT_BYTES: usize = 4 * 1024 * 1024;

pub(crate) struct Finished {
    test: DeclaredTest,
    run: TestRun,
    /// The failing expression or contract, already located in its source.
    detail: String,
}

/// Run every test on the selected engine. Native programs start in `directory`.
pub(crate) fn run(
    program: &ResolvedProgram,
    tests: Vec<DeclaredTest>,
    max_steps: Option<usize>,
    native: Option<NativeTestLimits>,
    directory: &Path,
    detail: impl Fn(&interpreter::FailureDetail) -> String,
) -> Result<Vec<Finished>, Vec<Diagnostic>> {
    let steps = max_steps.unwrap_or(interpreter::DEFAULT_MAX_STEPS);
    let mut finished = Vec::with_capacity(tests.len());
    for test in tests {
        let run = match native {
            Some(limits) => run_compiled(program, &test, limits, directory)?,
            None => declared_inputs::interpret(program, &test, steps)?,
        };
        let detail = run.detail.as_ref().map(&detail).unwrap_or_default();
        finished.push(Finished { test, run, detail });
    }
    Ok(finished)
}

fn run_compiled(
    program: &ResolvedProgram,
    test: &DeclaredTest,
    limits: NativeTestLimits,
    directory: &Path,
) -> Result<TestRun, Vec<Diagnostic>> {
    if limits.diagnostic_timing {
        return Err(vec![Diagnostic::io(
            "SPX-F118",
            "tests with declared inputs do not report --native-timing",
        )]);
    }
    let host = |what: &str, error: std::io::Error| {
        vec![Diagnostic::io(
            "SPX-I101",
            format!("cannot {what}: {error}"),
        )]
    };
    let (mut scratch, compiled) = if limits.wasm {
        let module = declared_inputs::emit_wasm(program, test).map_err(|error| vec![error])?;
        let scratch = native_scratch::Scratch::create("test.wasm", Some(&module))
            .map_err(|error| host("create the WebAssembly test module", error))?;
        (scratch, Ok(()))
    } else {
        let c_source = declared_inputs::emit_native(program, test).map_err(|error| vec![error])?;
        let leaf = format!("test{}", std::env::consts::EXE_SUFFIX);
        let scratch = native_scratch::Scratch::create(&leaf, None)
            .map_err(|error| host("create native test scratch", error))?;
        let compiled = codegen::compile_native_executable(&c_source, scratch.path());
        (scratch, compiled)
    };
    let result = compiled
        .map_err(|error| vec![error])
        .and_then(|()| {
            scratch
                .seal()
                .map_err(|error| host("seal native test executable", error))
        })
        .map(|()| {
            let command = if limits.wasm {
                node(scratch.path())
            } else {
                std::process::Command::new(scratch.path())
            };
            native_test::run_report(
                command,
                directory,
                NativeTestLimits {
                    max_output_bytes: REPORT_BYTES,
                    ..limits
                },
            )
        });
    scratch
        .discard()
        .map_err(|error| host("remove native test scratch", error))?;
    let (report, ending) = result?;
    Ok(declared_inputs::compiled_run(&report, &ending))
}

/// Node on the module, without the caller's environment: `NODE_OPTIONS` could
/// load other code into the runner.
fn node(module: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("node");
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default());
    // Windows needs it to start a process.
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command
        .args(["--input-type=commonjs", "--eval"])
        .arg(declared_inputs::wasm_runner())
        .arg(module);
    command
}

/// `semaprax test <file.spx>`: every `test_` case of one file.
pub(super) fn run_source(path: &Path, options: &ExecutionOptions) -> Result<(), u8> {
    let (program, text) = source_execution::checked_with_text(path, options.json)?;
    let tests =
        declared_inputs::tests(&program, false).map_err(|errors| report(&errors, options.json))?;
    if tests.is_empty() {
        eprintln!("this file has no `fn test_<name>() -> i64` with an explicit `@id`");
        return Err(1);
    }
    let resolved = hir::resolve(&program).map_err(|errors| report(&errors, options.json))?;
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let finished = run(
        &resolved,
        tests,
        options.max_steps,
        options.native_test,
        directory,
        |detail| contract_detail::single_file(path, &text, Some(detail)),
    )
    .map_err(|errors| report(&errors, options.json))?;
    publish(&finished, options)
}

/// Print the result of all tests and return the command's status.
pub(crate) fn publish(finished: &[Finished], options: &ExecutionOptions) -> Result<(), u8> {
    let target = match options.native_test {
        None => "interpreter",
        Some(limits) if limits.wasm => "wasm",
        Some(_) => "native",
    };
    let failures: Vec<Option<String>> = finished
        .iter()
        .map(|item| item.test.failure(&item.run))
        .collect();
    let failed = failures.iter().flatten().count();
    if options.json {
        let tests: Vec<_> = finished
            .iter()
            .zip(&failures)
            .map(|(item, failure)| {
                let files: Vec<_> = item
                    .run
                    .files
                    .iter()
                    .map(|(path, bytes)| {
                        serde_json::json!({
                            "path": String::from_utf8_lossy(path),
                            "text": String::from_utf8_lossy(bytes),
                        })
                    })
                    .collect();
                serde_json::json!({
                    "stable_id": item.test.stable_id(),
                    "name": item.test.name(),
                    "passed": failure.is_none(),
                    "outcome": item.run.outcome.kind(),
                    "result": match &item.run.outcome {
                        TestOutcome::Returned(value) => Some(value.to_string()),
                        _ => None,
                    },
                    "failure": failure,
                    "stdout": String::from_utf8_lossy(&item.run.stdout),
                    "stderr": String::from_utf8_lossy(&item.run.stderr),
                    "files": files,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "schema": "semaprax.declared-input-tests.v1",
                "target": target,
                "passed": failed == 0,
                "tests": tests,
            })
        );
    } else if options.summary {
        println!(
            "suite {} passed {failed} failed 0 skipped",
            finished.len() - failed
        );
    } else if failed == 0 {
        println!("tests passed ({} on declared inputs)", finished.len());
    } else {
        for (item, failure) in finished.iter().zip(&failures) {
            if let Some(failure) = failure {
                eprint!(
                    "failed {}: {failure}\n{}",
                    item.test.stable_id(),
                    item.detail
                );
            }
        }
        eprintln!("tests failed: {failed} of {}", finished.len());
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(1)
    }
}
