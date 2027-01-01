//! `semaprax test` for tests that declare their inputs, in a Project or in a
//! single file, on the interpreter or as native or WebAssembly programs.
use super::*;
use cli::execution::{ExecutionOptions, NativeTestLimits};
use semaprax::ast::Program;
use semaprax::declared_inputs::{self, DeclaredTest, TestOutcome, TestRun};
use semaprax::hir::ResolvedProgram;
use semaprax::properties::{sample_laws, LawSample};

#[path = "declared_tests/boundary.rs"]
pub(crate) mod boundary;

#[path = "declared_tests/case_timeout.rs"]
pub(super) mod case_timeout;

#[path = "declared_tests/examples.rs"]
pub(super) mod examples;

#[path = "declared_tests/private_project.rs"]
mod private_project;

type Mode = fn(&[String]) -> Result<(), u8>;

/// The run that an option of `semaprax test` selects in place of the tests'
/// own. Each one reads its other options itself.
pub(super) fn mode(args: &[String]) -> Option<Mode> {
    let modes: [(&str, Mode); 8] = [
        // First, so that it refuses every other mode beside it.
        (case_timeout::OPTION, case_timeout::run),
        ("--private-files", private_project::run),
        ("--only", edit_scope::run),
        ("--only-file", edit_scope::run),
        ("--from-recording", print_case),
        ("--as-test", effect_comparison::print_witness),
        ("--against", effect_comparison::run),
        ("--boundary-answers", boundary::run_boundary),
    ];
    modes
        .into_iter()
        .find(|(option, _)| args.iter().any(|argument| argument == option))
        .map(|(_, mode)| mode)
}

/// Room for the report of a test: its output and files, two digits a byte.
const REPORT_BYTES: usize = 4 * 1024 * 1024;

pub(crate) struct Finished {
    test: DeclaredTest,
    run: TestRun,
    /// The failing expression or contract, already located in its source.
    detail: String,
}

/// `source` without the functions in forms that no engine runs and that none of
/// `tests` reaches, or `None` where all of it is needed.
pub(crate) fn tested_part(source: &Program, tests: &[DeclaredTest]) -> Option<ResolvedProgram> {
    let tests: Vec<&str> = tests.iter().map(DeclaredTest::stable_id).collect();
    let part = project::without_untested(source, &tests)?;
    hir::resolve(&part).ok()
}

/// Run every test on the selected engine, without what the test does not reach
/// of `source`, the text of `program`. Native programs start in `directory`.
pub(crate) fn run(
    program: &ResolvedProgram,
    source: Option<&Program>,
    tests: Vec<DeclaredTest>,
    max_steps: Option<usize>,
    native: Option<NativeTestLimits>,
    directory: &Path,
    detail: impl Fn(&interpreter::FailureDetail) -> String,
) -> Result<Vec<Finished>, Vec<Diagnostic>> {
    let steps = declared_inputs::CommandSteps::named(max_steps);
    let mut finished = Vec::with_capacity(tests.len());
    // The runs of one test stand together and need the same part.
    let mut part: Option<(String, Option<ResolvedProgram>)> = None;
    for test in tests {
        if part.as_ref().is_none_or(|(id, _)| id != test.stable_id()) {
            let found = source.and_then(|source| tested_part(source, std::slice::from_ref(&test)));
            part = Some((test.stable_id().to_owned(), found));
        }
        let program = part
            .as_ref()
            .and_then(|(_, part)| part.as_ref())
            .unwrap_or(program);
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
        .and_then(|()| {
            let run = |command, stdin| {
                native_test::run_report(
                    command,
                    stdin,
                    directory,
                    NativeTestLimits {
                        max_output_bytes: REPORT_BYTES,
                        ..limits
                    },
                )
            };
            if !limits.wasm {
                return Ok(run(
                    native_child::command(scratch.path(), &[]),
                    std::process::Stdio::null(),
                ));
            }
            // The browser runtime exceeds the Windows command-line limit.
            // Keep it in its own identity-checked scratch file like the module.
            let mut runner = native_scratch::Scratch::create(
                "runner.cjs",
                Some(declared_inputs::wasm_runner().as_bytes()),
            )
            .map_err(|error| host("create WebAssembly test runner", error))?;
            let report = runner
                .seal()
                .map_err(|error| host("seal WebAssembly test runner", error))
                // Node's main-module loader cannot resolve Windows verbatim
                // scratch paths. Let Rust open the sealed script as stdin.
                .and_then(|()| {
                    std::fs::File::open(runner.path())
                        .map_err(|error| host("open WebAssembly test runner", error))
                })
                .map(|file| run(node(scratch.path()), file.into()));
            runner
                .discard()
                .map_err(|error| host("remove WebAssembly test runner", error))?;
            report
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
    command.args(["--input-type=commonjs", "-"]).arg(module);
    command
}

/// `semaprax test <file.spx>`: every `test_` case and, on the interpreter,
/// every law of one file.
pub(super) fn run_source(path: &Path, options: &ExecutionOptions) -> Result<(), u8> {
    let (mut program, text) = source_execution::checked_with_text(path, options.json)?;
    let (expanded, examples) =
        examples::checked(&text, &program, path).map_err(|errors| report(&errors, options.json))?;
    if let Some(expanded) = expanded {
        program = expanded;
    }
    let mut tests =
        declared_inputs::tests(&program, false).map_err(|errors| report(&errors, options.json))?;
    if let Some(selection) = &options.test_selection {
        for id in &selection.cases {
            if !tests.iter().any(|test| test.stable_id() == id) {
                return Err(report(
                    &[Diagnostic::io(
                        "SPX-P131",
                        format!("unknown test case {id}"),
                    )],
                    options.json,
                ));
            }
        }
        tests.retain(|test| selection.cases.iter().any(|id| id == test.stable_id()));
    }
    let mut laws = Vec::new();
    let declares_laws = program.functions.iter().any(|function| function.is_law());
    if options.native_test.is_none() && options.test_selection.is_none() {
        laws = sample_laws(&program, &[]);
    } else if declares_laws && options.native_test.is_some() {
        eprintln!("note: the laws of this file are sampled only without --target");
    }
    if tests.is_empty() && laws.is_empty() {
        if !declares_laws {
            eprintln!("this file has no `fn test_<name>()` without parameters and no `law`");
        }
        return Err(1);
    }
    let resolved = hir::resolve(&program).map_err(|errors| report(&errors, options.json))?;
    lint::prove_laws(
        vec![semaprax::project::CheckedModule::from(&resolved)],
        &mut laws,
    );
    require_decisions(&mut laws, options);
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let finished = run(
        &resolved,
        Some(&program),
        tests,
        options.max_steps,
        options.native_test,
        directory,
        |detail| contract_detail::single_file(path, &text, Some(detail)),
    )
    .map_err(|errors| report(&errors, options.json))?;
    publish_cases(&finished, &laws, options, &examples)
}

/// `--fail-undecided`: a law that is neither proved nor refuted fails.
pub(crate) fn require_decisions(laws: &mut [LawSample], options: &ExecutionOptions) {
    if options.fail_undecided {
        laws.iter_mut().for_each(LawSample::require_decision);
    }
}

/// Print what the laws showed and return the command's status. With `--json`
/// stdout belongs to the caller's report, so the lines go to stderr.
pub(crate) fn publish_laws(laws: &[LawSample], options: &ExecutionOptions) -> Result<(), u8> {
    let (failed, held, failures) = laws_text(laws);
    if laws.is_empty() {
        // Nothing to print.
    } else if options.json {
        eprint!("{held}{failures}");
    } else if options.summary {
        println!("laws {} passed {failed} failed", laws.len() - failed);
    } else {
        print!("{held}");
        eprint!("{failures}");
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(1)
    }
}

/// The number of failed laws, the lines of the others and the lines of those.
pub(crate) fn laws_text(laws: &[LawSample]) -> (usize, String, String) {
    let (mut failed, mut held, mut failures) = (0, String::new(), String::new());
    for law in laws {
        match law.failure() {
            None => held.push_str(&format!("{}\n", law.held_text())),
            Some(failure) => {
                failed += 1;
                failures.push_str(&format!("failed {}: {failure}\n", law.stable_id()));
            }
        }
    }
    if failed != 0 {
        failures.push_str(&format!("laws failed: {failed} of {}\n", laws.len()));
    }
    (failed, held, failures)
}

/// Print the result of all tests and return the command's status.
pub(crate) fn publish(
    finished: &[Finished],
    laws: &[LawSample],
    options: &ExecutionOptions,
) -> Result<(), u8> {
    publish_cases(finished, laws, options, &[])
}

fn publish_cases(
    finished: &[Finished],
    laws: &[LawSample],
    options: &ExecutionOptions,
    examples: &[serde_json::Value],
) -> Result<(), u8> {
    let laws_held = laws.iter().all(|law| law.failure().is_none());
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
    // The runs of one test stand together, so its first run states it once.
    let incomplete: Vec<&DeclaredTest> = finished
        .iter()
        .enumerate()
        .filter(|(index, item)| {
            item.test.combinations() > declared_inputs::MAX_RUNS
                && (*index == 0 || finished[index - 1].test.stable_id() != item.test.stable_id())
        })
        .map(|(_, item)| &item.test)
        .collect();
    let skipped = incomplete.iter().fold(0usize, |total, test| {
        total.saturating_add(test.combinations() - declared_inputs::MAX_RUNS)
    });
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
                let mut row = serde_json::json!({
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
                });
                if let Some(example) = examples.iter().find(|e| e["id"] == item.test.stable_id()) {
                    row["example"] = example.clone();
                }
                if !item.test.given().is_empty() {
                    row["given"] = serde_json::json!(item.test.given());
                }
                if !item.run.calls.is_empty() {
                    row["calls"] = serde_json::json!(item.run.calls);
                }
                row
            })
            .collect();
        let mut report = serde_json::json!({
            "schema": "semaprax.declared-input-tests.v1",
            "target": target,
            "passed": failed == 0 && incomplete.is_empty() && laws_held,
            "tests": tests,
        });
        if !incomplete.is_empty() {
            let rows = incomplete.iter().map(|test| {
                serde_json::json!({
                    "stable_id": test.stable_id(),
                    "ran": declared_inputs::MAX_RUNS,
                    "combinations": test.combinations(),
                })
            });
            report["incomplete"] = rows.collect();
        }
        if !laws.is_empty() {
            report["laws"] = laws.iter().map(LawSample::json).collect();
        }
        println!("{report}");
    } else if finished.is_empty() {
        // The file has only laws.
    } else if options.summary {
        println!(
            "suite {} passed {failed} failed {skipped} skipped",
            finished.len() - failed
        );
    } else if failed == 0 && incomplete.is_empty() {
        println!("tests passed ({} on declared inputs)", finished.len());
    } else {
        for (item, failure) in finished.iter().zip(&failures) {
            if let Some(failure) = failure {
                eprintln!("failed {}: {failure}", item.test.stable_id());
                if let Some(example) = examples.iter().find(|e| e["id"] == item.test.stable_id()) {
                    eprintln!(
                        "  inputs {} expected {} (rerun with --case {} --json)",
                        example["inputs"],
                        example["expected"],
                        item.test.stable_id()
                    );
                }
                if !item.test.given().is_empty() {
                    let given = item.test.given().iter();
                    let given: Vec<_> = given
                        .map(|answer| declared_inputs::shortened(answer))
                        .collect();
                    eprintln!("  given: {}", given.join(" "));
                }
                eprint!("{}", item.detail);
                if let Some(line) = &item.run.unpublished {
                    eprintln!("{line}");
                }
            }
        }
        for test in &incomplete {
            eprintln!(
                "incomplete {}: ran {} of {} combinations of its answers; give fewer answers, or split the test",
                test.stable_id(),
                declared_inputs::MAX_RUNS,
                test.combinations()
            );
        }
        if failed > 0 {
            eprintln!("tests failed: {failed} of {}", finished.len());
        }
    }
    // The JSON report above holds the laws.
    let laws_passed = if options.json {
        laws_held
    } else {
        publish_laws(laws, options).is_ok()
    };
    if failed == 0 && incomplete.is_empty() && laws_passed {
        Ok(())
    } else {
        Err(1)
    }
}
