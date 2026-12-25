//! Single-file source checking, build, execution, and diagnostic publication.

use super::*;

#[path = "source_execution/failure_site.rs"]
mod failure_site;

#[path = "source_execution/contract_detail.rs"]
pub(crate) mod contract_detail;

#[path = "source_execution/native_fault.rs"]
mod native_fault;

#[path = "source_execution/command_policy.rs"]
mod command_policy;
pub(super) use command_policy::{print_case, run_with_policy};

pub(super) fn run_interpret(args: &[String]) -> Result<(), u8> {
    let path = required_path(args, 1)?;
    if args[0] == "interpret" {
        if failure_site::selected(args) {
            return failure_site::run(args, &path);
        }
        if let Some(filtered) = contract_trace_options(args)? {
            return run_contract_trace(&filtered, &path);
        }
    }
    let (function, arguments, options) = interpret_options(args)?;
    let interpret = if args[0] == "interpret-strings" {
        interpreter::internal_strings::interpret
    } else {
        interpreter::interpret
    };
    let interpretation = interpret(&path, &function, &arguments, &options)
        .map_err(|errors| report(&errors, false))?;
    println!("{}", interpretation.envelope);
    if interpretation.returned {
        Ok(())
    } else {
        Err(1)
    }
}

fn contract_trace_options(args: &[String]) -> Result<Option<Vec<String>>, u8> {
    let mut filtered = args[..2].to_vec();
    let mut found = false;
    let mut index = 2;
    while index < args.len() {
        if args[index] == "--contract-trace" {
            if found {
                eprintln!("duplicate interpret option `--contract-trace`");
                return Err(2);
            }
            found = true;
            index += 1;
        } else {
            filtered.push(args[index].clone());
            index += 1;
            if index < args.len() {
                filtered.push(args[index].clone());
                index += 1;
            }
        }
    }
    Ok(found.then_some(filtered))
}

#[cfg(test)]
mod contract_trace_option_tests {
    use super::contract_trace_options;

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn contract_trace_flag_never_consumes_an_argument_value() {
        let value = args(&[
            "interpret",
            "x.spx",
            "--function",
            "app.main",
            "--arg",
            "--contract-trace",
        ]);
        assert_eq!(contract_trace_options(&value).unwrap(), None);
        let selected = args(&[
            "interpret",
            "x.spx",
            "--function",
            "app.main",
            "--contract-trace",
        ]);
        assert_eq!(
            contract_trace_options(&selected).unwrap(),
            Some(selected[..4].to_vec())
        );
        let duplicate = args(&["interpret", "x.spx", "--contract-trace", "--contract-trace"]);
        assert!(contract_trace_options(&duplicate).is_err());
    }
}

pub(super) fn run_contract_trace(args: &[String], path: &Path) -> Result<(), u8> {
    let (function, arguments, options) = interpret_options(args)?;
    if !arguments.is_empty() {
        eprintln!("contract trace requires a zero-argument function");
        return Err(2);
    }
    let (envelope, returned) = interpreter::contract_trace::run(path, &function, &options)
        .map_err(|errors| report(&errors, false))?;
    println!("{envelope}");
    if returned {
        Ok(())
    } else {
        Err(1)
    }
}
#[path = "source_execution/contract_verdict.rs"]
pub(super) mod contract_verdict;
#[path = "source_execution/diagnostic_pages.rs"]
pub(super) mod diagnostic_pages;
#[path = "source_execution/fused_profile.rs"]
mod fused_profile;
#[path = "source_execution/matrix.rs"]
pub(super) mod matrix;
#[path = "source_execution/project_goals.rs"]
mod project_goals;

pub(super) fn checked(path: &Path) -> Result<semaprax::ast::Program, u8> {
    checked_for_output(path, false)
}

pub(super) fn checked_for_output(path: &Path, json: bool) -> Result<semaprax::ast::Program, u8> {
    checked_with_text(path, json).map(|(program, _)| program)
}

pub(super) fn checked_with_text(
    path: &Path,
    json: bool,
) -> Result<(semaprax::ast::Program, String), u8> {
    let (program, text) = load_with_text(path).map_err(|errors| report(&errors, json))?;
    let diagnostics = verify::verify(&program);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        Err(report(&diagnostics, json))
    } else {
        Ok((program, text))
    }
}

pub(super) fn load(path: &Path) -> Result<semaprax::ast::Program, Vec<Diagnostic>> {
    load_with_text(path).map(|(program, _)| program)
}

/// Read once, so attached fixes bind to the bytes that were checked.
pub(super) fn load_checked(
    path: &Path,
    json: bool,
) -> Result<(semaprax::ast::Program, String), u8> {
    let source = std::fs::read_to_string(path).map_err(|error| {
        report(
            &[Diagnostic::io(
                "SPX-I001",
                format!("cannot read {}: {error}", path.display()),
            )],
            json,
        )
    })?;
    match parse(&source, path) {
        Ok(program) => Ok((program, source)),
        Err(error) => {
            report_fixable(&source, path, &[error], json);
            Err(1)
        }
    }
}

/// `report_all`, with an additive `fix` member on each JSON row whose exact
/// edit was checked. Rows without one keep their original bytes.
pub(super) fn report_fixable(source: &str, path: &Path, errors: &[Diagnostic], json: bool) {
    if !json {
        return report_all(errors, json);
    }
    let fixes = cli::editor_buffer::attach::attach(source, path, errors);
    for (error, fix) in errors.iter().zip(fixes) {
        let Some(fix) = fix else {
            report_all(std::slice::from_ref(error), json);
            continue;
        };
        let mut row = String::new();
        let _ = error.write_json_row(&mut row);
        row.pop();
        // As in `report_all`, a closed stream keeps the compiler's status.
        let _ = std::io::Write::write_all(
            &mut std::io::stdout().lock(),
            format!("{row},\"fix\":{fix}}}\n").as_bytes(),
        );
    }
}

fn load_with_text(path: &Path) -> Result<(semaprax::ast::Program, String), Vec<Diagnostic>> {
    let source = std::fs::read_to_string(path).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-I001",
            format!("cannot read {}: {error}", path.display()),
        )]
    })?;
    let program = parse(&source, path).map_err(|error| vec![error])?;
    Ok((program, source))
}

pub(super) fn required_path(args: &[String], index: usize) -> Result<PathBuf, u8> {
    args.get(index).map(PathBuf::from).ok_or_else(|| {
        eprintln!("missing file path; run `semaprax help` for usage");
        2
    })
}

pub(super) fn build_source(options: &cli::build::BuildOptions, input: &Path) -> Result<(), u8> {
    if options.fused_account.is_some() {
        return fused_profile::build(options, input);
    }
    if matches!(
        options.profile.as_deref(),
        Some("internal-strings-v1" | "text-toolkit-v1")
    ) {
        let output = options.output.as_deref().expect("source output");
        let builder = if options.profile.as_deref() == Some("text-toolkit-v1") {
            wasm::internal_strings::build_toolkit_web_from_source
        } else {
            wasm::internal_strings::build_web_from_source
        };
        builder(input, output, &options.exports).map_err(|errors| report(&errors, options.json))?;
        report_source_build_success(options, "internal String web package", output, None);
        return Ok(());
    }
    let output = options
        .output
        .as_deref()
        .expect("source build options always have an output");
    if options.profile.as_deref() == Some(interpreter::partition_source::PROFILE) {
        if options.target == "wasm" {
            let package = interpreter::partition_source::emit_wasm(input)
                .map_err(|errors| report(&errors, options.json))?;
            package
                .publish(output)
                .map_err(|error| report(&[error], options.json))?;
            report_source_build_success(
                options,
                "paired Core Wasm byte partition package",
                output,
                None,
            );
            return Ok(());
        }
        let c_source = interpreter::partition_source::emit_native(input)
            .map_err(|errors| report(&errors, options.json))?;
        let destination = cli::build::SourceNativeOutput::prepare(output)
            .map_err(|error| report(&[error], options.json))?;
        publish_native_source(&c_source, destination, options.json)?;
        report_source_build_success(options, "native byte partition executable", output, None);
        return Ok(());
    }
    let program = checked_for_output(input, options.json)?;
    match options.target.as_str() {
        "native" => {
            let destination = cli::build::SourceNativeOutput::prepare(output)
                .map_err(|error| report(&[error], options.json))?;
            // A program that writes files or reads the environment takes
            // `--allow-write`, `--allow-read` and `--allow-env` itself.
            let c_source = if semaprax::source_grants::selects(&program.permits) {
                codegen::emit_c_with_source_grants(&program)
            } else if semaprax::source_command::runs_as_command(&program.permits) {
                codegen::emit_c_with_source_command(&program)
            } else {
                codegen::emit_c(&program)
            }
            .map_err(|error| report(&[error], options.json))?;
            publish_native_source(&c_source, destination, options.json)?;
            report_source_build_success(options, "native executable", output, None);
        }
        "web" | "wasm" => {
            if options.exports.is_empty() {
                let build = if options.certify {
                    wasm::build_web_through_host
                } else {
                    wasm::build_web
                };
                build(&program, output).map_err(|error| report(&[error], options.json))?;
            } else {
                let build = if options.certify {
                    wasm::build_web_with_scalar_exports_through_host
                } else {
                    wasm::build_web_with_scalar_exports
                };
                build(&program, output, &options.exports)
                    .map_err(|error| report(&[error], options.json))?;
            }
            if options.certify {
                write_receipt(&program, output).map_err(|errors| report(&errors, options.json))?;
            }
            report_source_build_success(options, "web package", output, None);
        }
        "native-callable" => {
            let function = options
                .function
                .as_deref()
                .expect("validated build options");
            let bundle = codegen::build_native_callable_bundle(&program, function, output)
                .map_err(|error| report(&[error], options.json))?;
            if options.json {
                report_source_build_success(
                    options,
                    "native-callable bundle",
                    bundle.output_directory(),
                    Some(bundle.manifest_sha256()),
                );
            } else {
                println!(
                    "built native-callable bundle {} (manifest sha256:{})",
                    terminal_field(&bundle.output_directory().to_string_lossy()),
                    bundle.manifest_sha256()
                );
            }
        }
        _ => unreachable!("validated build target"),
    }
    Ok(())
}

/// Write the Kernel-0 receipt of the published module beside it.
fn write_receipt(program: &semaprax::ast::Program, output: &Path) -> Result<(), Vec<Diagnostic>> {
    let failed = |error: std::io::Error| {
        vec![Diagnostic::io(
            "SPX-I305",
            format!("cannot write the receipt of the built module: {error}"),
        )]
    };
    let module = std::fs::read(output.join("app.wasm")).map_err(failed)?;
    let receipt = semaprax::wasm_receipt::render(program, &module)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join(semaprax::wasm_receipt::FILE_NAME))
        .and_then(|mut file| file.write_all(receipt.as_bytes()))
        .map_err(failed)
}

fn publish_native_source(
    c_source: &str,
    mut destination: cli::build::SourceNativeOutput,
    json: bool,
) -> Result<(), u8> {
    let leaf = format!("program{}", std::env::consts::EXE_SUFFIX);
    let mut scratch = native_scratch::Scratch::create(&leaf, None).map_err(|error| {
        report(
            &[Diagnostic::io(
                "SPX-I301",
                format!("cannot create native build scratch: {error}"),
            )],
            json,
        )
    })?;
    codegen::compile_native_executable(c_source, scratch.path())
        .map_err(|error| report(&[error], json))?;
    scratch.seal().map_err(|error| {
        report(
            &[Diagnostic::io(
                "SPX-I301",
                format!("cannot seal native build scratch: {error}"),
            )],
            json,
        )
    })?;
    destination
        .publish(scratch.path())
        .map_err(|error| report(&[error], json))?;
    let _ = scratch.cleanup();
    Ok(())
}

pub(super) fn report_source_build_success(
    options: &cli::build::BuildOptions,
    product: &str,
    output: &Path,
    manifest_sha256: Option<&str>,
) {
    if options.json {
        let mut value = serde_json::json!({
            "status": "built",
            "target": options.target,
            "product": product,
            "output": output.display().to_string(),
        });
        if let Some(digest) = manifest_sha256 {
            value["manifest_sha256"] = serde_json::Value::String(digest.to_owned());
        }
        println!("{value}");
    } else {
        println!(
            "built {product} {}",
            terminal_field(&output.to_string_lossy())
        );
    }
}

fn compile_native(c_source: &str) -> Result<native_scratch::Scratch, u8> {
    let leaf = format!("program{}", std::env::consts::EXE_SUFFIX);
    let mut scratch = native_scratch::Scratch::create(&leaf, None).map_err(|error| {
        report(
            &[Diagnostic::io(
                "SPX-I101",
                format!("cannot create native run scratch: {error}"),
            )],
            false,
        )
    })?;
    codegen::compile_native_executable(c_source, scratch.path())
        .map_err(|error| report(&[error], false))?;
    scratch.seal().map_err(|error| {
        report(
            &[Diagnostic::io(
                "SPX-I101",
                format!("cannot seal native run scratch: {error}"),
            )],
            false,
        )
    })?;
    Ok(scratch)
}

/// Run the selected input. A step profile goes to stderr after the program's
/// own output, so stdout and the exit status stay those of an ordinary run.
pub(super) fn run_selected_input(options: &cli::execution::ExecutionOptions) -> Result<(), u8> {
    use cli::execution::ExecutionInput;
    let run = || match &options.input {
        ExecutionInput::Source(path) if options.fused_account.is_some() => {
            run_fused_source(path, options)
        }
        ExecutionInput::Source(path) if options.native => {
            run_native_source(path, &options.arguments, &options.grants)
        }
        ExecutionInput::Source(path) => run_interpreted_source(path, options),
        ExecutionInput::Project(manifest_path) => {
            cli::project_runtime::execute_held("run", manifest_path, options)
        }
    };
    let Some(limit) = options.step_profile else {
        return run();
    };
    let (result, observed) = interpreter::observation::observe(false, run);
    if let Some(profile) = observed.step_profile(limit) {
        eprint!("{profile}");
    }
    result
}

pub(super) fn run_native_source(
    path: &Path,
    arguments: &[String],
    grants: &semaprax::source_grants::Grants,
) -> Result<(), u8> {
    // Source rejection cannot acquire scratch or cleanup authority.
    let (program, text) = checked_with_text(path, false)?;
    let granted = granted_run(&program.permits, grants)?;
    let command = granted || semaprax::source_command::selects_single_file(&program.permits);
    if !command && !arguments.is_empty() {
        return Err(refuse_program_arguments());
    }
    let c_source = if granted {
        codegen::emit_c_with_source_grants(&program)
    } else if semaprax::source_command::runs_as_command(&program.permits) {
        codegen::emit_c_with_source_command(&program)
    } else {
        codegen::emit_c(&program)
    }
    .map_err(|error| report(&[error], false))?;
    let scratch = compile_native(&c_source)?;
    // The program takes its flags before its arguments, and opens the
    // directories and reads the named variables itself.
    let status = Command::new(scratch.path())
        .args(grants.arguments())
        .args(arguments)
        .status()
        .map_err(|error| {
            eprintln!("cannot run {}: {error}", scratch.path().display());
            1
        })?;
    if command {
        // A command-line program's exit status is its own result.
        let _ = scratch.cleanup();
        cli::help::mark_program_exit_status();
        return match child_result_code(&status) {
            0 => Ok(()),
            code => Err(code),
        };
    }
    if !status.success() {
        let code = child_result_code(&status);
        eprint!("{}", native_fault::location(path, &text, &program, code));
        return Err(native_fault::run_status(code));
    }
    // Failures retain their exact scratch for inspection. Even successful
    // cleanup cannot replace the child status with a secondary cleanup error.
    let _ = scratch.cleanup();
    Ok(())
}

pub(super) fn run_interpreted_source(
    path: &Path,
    options: &cli::execution::ExecutionOptions,
) -> Result<(), u8> {
    if let Some(account) = options.partition_account {
        let result = interpreter::partition_source::run(path, account)
            .map_err(|errors| report(&errors, options.json))?;
        println!("{}", result.envelope);
        return result.returned.then_some(()).ok_or(1);
    }
    let defaults = interpreter::InterpreterOptions::default();
    let interpreter_options = interpreter::InterpreterOptions::new(
        options.max_bytes.unwrap_or(defaults.max_bytes),
        options.max_steps.unwrap_or(interpreter::RUN_MAX_STEPS),
    )
    .map_err(|error| report(&[error], options.json))?;

    // The bounded stdout profile is a distinct interpreter seam because the
    // canonical `semaprax.interpret.v1` profile is deliberately effect-free.
    // Preliminary loading and verification publish through the requested
    // diagnostic mode so that `run --json` never falls back to human text.
    let (program, text) = checked_with_text(path, options.json)?;
    let granted = granted_run(&program.permits, &options.grants)?;
    // Persistent identities survive renames; default execution follows the
    // verified declaration named main and then forwards its exact identity.
    let entry = program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .map_or_else(|| "app.main".to_owned(), |main| main.stable_id.clone());
    if granted || semaprax::source_command::selects_single_file(&program.permits) {
        let resolved = hir::resolve(&program).map_err(|errors| report(&errors, options.json))?;
        return run_source_command(
            path,
            &resolved,
            &entry,
            options,
            &interpreter_options,
            |failure| contract_detail::single_file(path, &text, failure),
        );
    }
    if !options.arguments.is_empty() {
        return Err(refuse_program_arguments());
    }
    if semaprax::source_command::prints_only(&program.permits) {
        let resolved = hir::resolve(&program).map_err(|errors| report(&errors, options.json))?;
        let execute =
            |steps| hosted_interpreter::execute_source_command(&resolved, &entry, &[], None, steps);
        let hosted = execute(interpreter_options.max_steps)
            .map_err(|errors| report(&errors, options.json))?;
        let needed = command_needs(&hosted.evaluation, options.json, execute);
        let unpublished = hosted.unpublished;
        let hosted = hosted_interpreter::HostedStdoutTranscript {
            evaluation: hosted.evaluation,
            transcript: hosted.stdout,
        };
        let detail = contract_detail::single_file(path, &text, hosted.evaluation.failure.as_ref());
        let result =
            publish_interpreted_stdout(hosted, &interpreter_options, options.json, &detail, needed);
        report_unpublished(unpublished.as_deref(), options.json);
        return result;
    }

    // The canonical profile keeps its pinned closed boundary; a program it
    // refuses whose closure fits the internal String profile (user functions
    // that take or return `string`) runs there instead.
    let checked = interpreter::source_entry::CheckedSource {
        program: &program,
        text: &text,
    };
    let envelope_use = if options.json {
        interpreter::source_entry::EnvelopeUse::Published
    } else {
        interpreter::source_entry::EnvelopeUse::OutcomeOnly
    };
    let interpret = |limits: &interpreter::InterpreterOptions| {
        interpreter::source_entry::interpret_checked(path, checked, &entry, limits, envelope_use)
    };
    let interpretation =
        interpret(&interpreter_options).map_err(|errors| report(&errors, options.json))?;
    if options.json {
        println!("{}", interpretation.envelope);
        return interpretation.returned.then_some(()).ok_or(1);
    }
    let detail = contract_detail::single_file(path, &text, interpretation.failure.as_ref());
    let budget = interpreter_options.max_steps;
    publish_interpretation(&interpretation.envelope, &detail, || {
        let needed = cli::step_budget::measurement(budget).and_then(|steps| {
            let limits =
                interpreter::InterpreterOptions::new(interpreter_options.max_bytes, steps).ok()?;
            let measured: serde_json::Value = serde_json::from_str(
                &interpreter::observation::unobserved(|| interpret(&limits))
                    .ok()?
                    .envelope,
            )
            .ok()?;
            let fuel = &measured["payload"]["fuel"];
            let used = usize::try_from(fuel["steps_used"].as_u64()?).ok()?;
            Some(if fuel["exhausted"] == true {
                Err(steps)
            } else {
                Ok(used)
            })
        });
        cli::step_budget::refusal("single-file", budget, needed)
    })
}

/// After the failure report, say how much output the failed run had staged.
fn report_unpublished(line: Option<&str>, json: bool) {
    if let (Some(line), false) = (line, json) {
        eprintln!("{line}");
    }
}

/// The steps of a run that exhausted its budget, measured by running it again.
/// Its output waits for its end, so the measurement publishes nothing.
fn command_needs(
    spent: &interpreter::ResolvedEvaluation,
    json: bool,
    execute: impl FnOnce(usize) -> Result<hosted_interpreter::HostedSourceCommand, Vec<Diagnostic>>,
) -> Option<Result<usize, usize>> {
    use interpreter::ResolvedEvaluationOutcome::FuelExhausted;

    if json || !matches!(spent.outcome, FuelExhausted) {
        return None;
    }
    cli::step_budget::command_needs(spent.max_steps, |steps| {
        let measured = execute(steps).ok()?.evaluation;
        Some((!matches!(measured.outcome, FuelExhausted)).then_some(measured.steps_used))
    })
}

/// Standard input of a single-file program that permits `process.stdin.read`:
/// read whole before `main` starts, within the bytes it shares with the
/// arguments (`source_command::INPUT_BYTES`). A longer input is refused with
/// the words and the status 2 of the native adapter. Without the permit nothing is read.
fn snapshot_stdin(
    program: &semaprax::hir::ResolvedProgram,
    arguments: &[String],
) -> Result<Vec<u8>, u8> {
    use std::io::Read;

    const CAPACITY: usize = semaprax::source_command::INPUT_BYTES;
    if !semaprax::source_command::reads_stdin(&program.permits) {
        return Ok(Vec::new());
    }
    let used: usize = arguments.iter().map(String::len).sum();
    let mut bytes = Vec::new();
    let read = std::io::stdin()
        .lock()
        .take(CAPACITY as u64 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > CAPACITY.saturating_sub(used) {
        eprintln!("{}", semaprax::source_command::STDIN_REFUSAL);
        return Err(2);
    }
    Ok(bytes)
}

/// Whether this run of a single file has the flags that grant
/// (`semaprax::source_grants`), after the refusals both engines share: a flag
/// whose permit the module lacks, and a permit to write files or to read the
/// environment without its flag. Each is one line and status 2.
fn granted_run(permits: &[String], grants: &semaprax::source_grants::Grants) -> Result<bool, u8> {
    if let Some(refusal) = semaprax::source_grants::refusal(permits, grants) {
        eprintln!("{refusal}");
        return Err(2);
    }
    Ok(!grants.is_empty() || semaprax::source_grants::selects(permits))
}

fn refuse_program_arguments() -> u8 {
    eprintln!(
        "run passes arguments after `--` only to a command-line program; add `process.args.read` to the module permits and read them with `args_len()` and `arg_utf8(i)`"
    );
    2
}

/// Single-file command-line programs (`docs/TEXT-TOOLKIT-V1.md`): argv after
/// `--`, read-only file text below the current directory when the module
/// permits `fs.read`, the time of the start when it permits `clock.read`, both
/// staged channels, and `main`'s result as the exit status.
fn run_source_command(
    path: &Path,
    program: &semaprax::hir::ResolvedProgram,
    entry: &str,
    options: &cli::execution::ExecutionOptions,
    interpreter_options: &interpreter::InterpreterOptions,
    contract_detail: impl Fn(Option<&interpreter::FailureDetail>) -> String,
) -> Result<(), u8> {
    use hosted_interpreter::CommandSteps;
    use interpreter::ResolvedEvaluationOutcome;

    let stdin = snapshot_stdin(program, &options.arguments)?;
    let clock_ms = hosted_interpreter::system_time_ms();
    let grants = &options.grants;
    let granted = !grants.is_empty() || semaprax::source_grants::selects(&program.permits);
    let refuse = |refusal: String| {
        eprintln!("{refusal}");
        2
    };
    let environment =
        semaprax::source_grants::environment(&program.permits, grants).map_err(refuse)?;
    // Each directory opens before `main` starts, or the run does not start.
    #[cfg(unix)]
    if granted {
        semaprax::source_grants::GrantedFiles::open(&program.permits, grants).map_err(refuse)?;
    }
    let execute = |steps| {
        #[cfg(unix)]
        if granted {
            let mut files =
                semaprax::source_grants::GrantedFiles::open(&program.permits, grants).ok();
            let directories = files.as_ref().map_or_else(Vec::new, |files| files.texts());
            return hosted_interpreter::execute_granted_source_command(
                program,
                entry,
                &options.arguments,
                &stdin,
                files
                    .as_mut()
                    .map(|files| files as &mut dyn semaprax::filesystem_provider::FileProvider),
                directories,
                environment.clone(),
                clock_ms,
                steps,
            );
        }
        #[cfg(unix)]
        let mut files = program
            .permits
            .iter()
            .any(|permit| permit == "fs.read")
            .then(|| {
                std::env::current_dir().ok().and_then(|root| {
                    semaprax::filesystem_provider::ScopedFileProvider::open(
                        root,
                        semaprax::filesystem_provider::FileAccess::ReadOnly,
                    )
                    .ok()
                })
            })
            .flatten();
        #[cfg(unix)]
        let provider = files
            .as_mut()
            .map(|files| files as &mut dyn semaprax::filesystem_provider::FileProvider);
        #[cfg(not(unix))]
        let provider = None;
        hosted_interpreter::execute_source_command_with_stdin(
            program,
            entry,
            &options.arguments,
            &stdin,
            provider,
            clock_ms,
            steps,
        )
    };
    // Without `--max-steps` the budget grows with what the program reads.
    let steps = CommandSteps::named(options.max_steps);
    let hosted = execute(steps).map_err(|errors| report(&errors, options.json))?;
    // A second run only measures; one that writes files is not run twice.
    let writes = (program.permits.iter()).any(|permit| permit == "fs.write");
    let needed = (!writes)
        .then(|| {
            command_needs(&hosted.evaluation, options.json, |steps| {
                execute(CommandSteps::Exactly(steps))
            })
        })
        .flatten();
    let exit = match &hosted.evaluation.outcome {
        ResolvedEvaluationOutcome::ReturnedI64(value) => {
            if !semaprax::source_command::EXIT_STATUS_RANGE.contains(value) {
                let message = format!(
                    "command-line program `main` returned {value}, outside the exit status range 0..=255"
                );
                // The position of `main`, which the native program names too.
                let main = program
                    .functions
                    .iter()
                    .find(|function| function.id == program.entrypoint);
                let refusal = match main {
                    Some(main) => Diagnostic::error("SPX-F116", message, main.span)
                        .at_path(path.display().to_string()),
                    None => Diagnostic::io("SPX-F116", message),
                };
                let status = report(&[refusal], options.json);
                let staged =
                    semaprax::source_command::unpublished_output(&hosted.stdout, &hosted.stderr);
                report_unpublished(staged.as_deref(), options.json);
                return Err(status);
            }
            Some(*value as u8)
        }
        _ => None,
    };
    if options.json {
        let outcome = match &hosted.evaluation.outcome {
            ResolvedEvaluationOutcome::ReturnedI64(value) => {
                format!("{{\"kind\":\"returned\",\"type\":\"i64\",\"value\":\"{value}\"}}")
            }
            ResolvedEvaluationOutcome::LanguageFailure(status) => {
                format!("{{\"kind\":\"failed\",\"status\":{}}}", status.to_json())
            }
            ResolvedEvaluationOutcome::FuelExhausted => "{\"kind\":\"fuel_exhausted\"}".to_owned(),
            ResolvedEvaluationOutcome::CallDepthExceeded => {
                "{\"kind\":\"call_depth_exceeded\"}".to_owned()
            }
            ResolvedEvaluationOutcome::GuardError(detail) => {
                return Err(report(&[Diagnostic::io("SPX-F105", detail)], true));
            }
        };
        let envelope = format!(
            "{{\"schema\":\"semaprax.single-file-command.v1\",\"fuel\":{{\"steps_used\":{},\"max_steps\":{}}},\"outcome\":{outcome},\"stdout\":{},\"stderr\":{}}}",
            hosted.evaluation.steps_used,
            hosted.evaluation.max_steps,
            serde_json::to_string(&hosted.stdout).expect("bytes serialize"),
            serde_json::to_string(&hosted.stderr).expect("bytes serialize"),
        );
        if envelope.len() > interpreter_options.max_bytes {
            return Err(report(
                &[Diagnostic::io(
                    "SPX-F104",
                    "single-file run output exceeds the max-bytes budget; refusing to truncate",
                )],
                true,
            ));
        }
        println!("{envelope}");
    }
    let result = match (exit, hosted.evaluation.outcome) {
        (Some(code), _) => {
            if !options.json {
                let written = std::io::stderr()
                    .write_all(&hosted.stderr)
                    .and_then(|()| std::io::stdout().write_all(&hosted.stdout))
                    .and_then(|()| std::io::stdout().flush());
                written.map_err(|error| {
                    report(
                        &[Diagnostic::io(
                            "SPX-I101",
                            format!("cannot write program output: {error}"),
                        )],
                        false,
                    )
                })?;
            }
            cli::help::mark_program_exit_status();
            match code {
                0 => Ok(()),
                code => Err(code),
            }
        }
        (None, ResolvedEvaluationOutcome::LanguageFailure(status)) => {
            if !options.json {
                let detail = contract_detail(hosted.evaluation.failure.as_ref());
                let (sentence, meaning) =
                    single_file_meaning(status.domain_id(), u64::from(status.code()), &detail);
                eprint!(
                    "{sentence}single-file execution failed with language status {}{meaning}\n{detail}",
                    status.to_json(),
                );
            }
            Err(1)
        }
        (None, ResolvedEvaluationOutcome::FuelExhausted) => {
            if !options.json {
                eprintln!(
                    "{}",
                    cli::step_budget::refusal("single-file", hosted.evaluation.max_steps, needed)
                );
            }
            Err(1)
        }
        (None, ResolvedEvaluationOutcome::CallDepthExceeded) => {
            if !options.json {
                eprintln!(
                    "{}",
                    interpreter::call_depth_refusal("single-file execution")
                );
            }
            Err(1)
        }
        (None, ResolvedEvaluationOutcome::GuardError(detail)) => {
            Err(report(&[Diagnostic::io("SPX-F105", detail)], options.json))
        }
        (None, ResolvedEvaluationOutcome::ReturnedI64(_)) => {
            unreachable!("returned values map to an exit status")
        }
    };
    report_unpublished(hosted.unpublished.as_deref(), options.json);
    result
}

pub(super) fn run_network_project(options: &cli::execution::NetworkRunOptions) -> Result<(), u8> {
    use interpreter::CommandEvaluationOutcome;

    const MAX_COMMAND_INPUT_BYTES: usize = 65_536;
    let fixture = read_bounded_file(
        &options.fixture_path,
        semaprax::network_provider::MAX_NETWORK_FIXTURE_BYTES,
        "network fixture",
    )?;
    let fixture = String::from_utf8(fixture).map_err(|_| {
        report(
            &[Diagnostic::io("SPX-F110", "network fixture is not UTF-8")],
            false,
        )
    })?;
    let mut provider = semaprax::network_provider::FixtureNetworkProvider::from_json(&fixture)
        .map_err(|error| report(&[error], false))?;
    let stdin = match &options.stdin_path {
        Some(path) => read_bounded_file(path, MAX_COMMAND_INPUT_BYTES, "network stdin")?,
        None => Vec::new(),
    };
    let argument_bytes = options
        .arguments
        .iter()
        .try_fold(0usize, |total, argument| {
            total
                .checked_add(argument.len())
                .filter(|sum| *sum <= MAX_COMMAND_INPUT_BYTES)
        });
    if argument_bytes
        .and_then(|total| total.checked_add(stdin.len()))
        .is_none_or(|total| total > MAX_COMMAND_INPUT_BYTES)
    {
        return Err(report(
            &[Diagnostic::io(
                "SPX-F111",
                "network command argv and stdin exceed the 65536-byte invocation limit",
            )],
            false,
        ));
    }
    let input = hosted_interpreter::HostedCommandInput {
        arguments: options.arguments.clone(),
        stdin,
    };
    let max_steps = options
        .max_steps
        .unwrap_or_else(|| interpreter::InterpreterOptions::default().max_steps);
    let result = project::with_authenticated_project(&options.manifest_path, |snapshot| {
        snapshot.execute_network_command(&input, &mut provider, max_steps)
    })
    .map_err(|errors| report(&errors, false))?;

    std::io::stdout()
        .write_all(&result.stdout)
        .map_err(|error| {
            report(
                &[Diagnostic::io(
                    "SPX-I101",
                    format!("cannot write stdout: {error}"),
                )],
                false,
            )
        })?;
    std::io::stderr()
        .write_all(&result.stderr)
        .map_err(|error| {
            report(
                &[Diagnostic::io(
                    "SPX-I101",
                    format!("cannot write stderr: {error}"),
                )],
                false,
            )
        })?;
    match result.evaluation.outcome {
        CommandEvaluationOutcome::ReturnedBool(true) => Ok(()),
        CommandEvaluationOutcome::ReturnedBool(false) => Err(1),
        CommandEvaluationOutcome::LanguageFailure(status) => {
            eprintln!(
                "network command failed with language status {}",
                status.to_json()
            );
            Err(1)
        }
        CommandEvaluationOutcome::FuelExhausted => {
            eprintln!("network command exhausted its step budget");
            Err(1)
        }
        CommandEvaluationOutcome::CallDepthExceeded => {
            eprintln!("{}", interpreter::call_depth_refusal("network command"));
            Err(1)
        }
        CommandEvaluationOutcome::GuardError(detail) => {
            Err(report(&[Diagnostic::io("SPX-F105", detail)], false))
        }
    }
}

fn read_bounded_file(path: &Path, max_bytes: usize, label: &str) -> Result<Vec<u8>, u8> {
    let file = std::fs::File::open(path).map_err(|error| {
        report(
            &[Diagnostic::io(
                "SPX-I001",
                format!("cannot read {label} {}: {error}", path.display()),
            )],
            false,
        )
    })?;
    let mut bytes = Vec::with_capacity(max_bytes.min(64 * 1024));
    file.take(max_bytes.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            report(
                &[Diagnostic::io(
                    "SPX-I001",
                    format!("cannot read {label} {}: {error}", path.display()),
                )],
                false,
            )
        })?;
    if bytes.len() > max_bytes {
        return Err(report(
            &[Diagnostic::io(
                "SPX-F111",
                format!("{label} exceeds the {max_bytes}-byte limit"),
            )],
            false,
        ));
    }
    Ok(bytes)
}

/// `exhausted` renders the refusal of a run that spent its step budget.
pub(super) fn publish_interpretation(
    envelope: &str,
    detail: &str,
    exhausted: impl FnOnce() -> String,
) -> Result<(), u8> {
    match interpretation_text(envelope, detail, exhausted) {
        Ok(Ok(value)) => {
            println!("{value}");
            Ok(())
        }
        Ok(Err(failure)) => {
            eprintln!("{failure}");
            Err(1)
        }
        Err(error) => Err(report(&[error], false)),
    }
}

/// The returned value, or the text of a run that did not return one.
pub(crate) fn interpretation_text(
    envelope: &str,
    detail: &str,
    exhausted: impl FnOnce() -> String,
) -> Result<Result<String, String>, Diagnostic> {
    let parsed: serde_json::Value = serde_json::from_str(envelope).map_err(|error| {
        Diagnostic::io(
            "SPX-F106",
            format!("interpreter returned an invalid execution envelope: {error}"),
        )
    })?;
    let outcome = &parsed["payload"]["outcome"];
    match outcome["kind"].as_str() {
        Some("returned") => Ok(Ok(outcome["value"].as_str().unwrap_or("").to_owned())),
        Some("failed") => {
            let status = &outcome["status"];
            let domain = status["domain_id"].as_str().unwrap_or("unknown");
            let code = status["code"].as_u64().unwrap_or(0);
            let mut text = format!(
                "single-file execution failed with language status {}/{domain}/{code}{}\n{detail}",
                status["schema"].as_str().unwrap_or("semaprax.status.v1"),
                status_meaning(domain, code)
            );
            // The caller ends the text with its own line break.
            text.truncate(text.trim_end_matches('\n').len());
            Ok(Err(text))
        }
        Some("fuel_exhausted") => Ok(Err(exhausted())),
        Some("call_depth_exceeded") => Ok(Err(interpreter::call_depth_refusal(
            "single-file execution",
        ))),
        _ => Err(Diagnostic::io(
            "SPX-F106",
            "interpreter envelope has an unknown outcome",
        )),
    }
}

pub(super) fn publish_interpreted_stdout(
    hosted: hosted_interpreter::HostedStdoutTranscript,
    options: &interpreter::InterpreterOptions,
    json: bool,
    detail: &str,
    needed: Option<Result<usize, usize>>,
) -> Result<(), u8> {
    use interpreter::ResolvedEvaluationOutcome;

    if json {
        let outcome = match &hosted.evaluation.outcome {
            ResolvedEvaluationOutcome::ReturnedI64(value) => {
                format!("{{\"kind\":\"returned\",\"type\":\"i64\",\"value\":\"{value}\"}}")
            }
            ResolvedEvaluationOutcome::LanguageFailure(status) => {
                format!("{{\"kind\":\"failed\",\"status\":{}}}", status.to_json())
            }
            ResolvedEvaluationOutcome::FuelExhausted => "{\"kind\":\"fuel_exhausted\"}".to_owned(),
            ResolvedEvaluationOutcome::CallDepthExceeded => {
                "{\"kind\":\"call_depth_exceeded\"}".to_owned()
            }
            ResolvedEvaluationOutcome::GuardError(detail) => {
                return Err(report(&[Diagnostic::io("SPX-F105", detail)], true));
            }
        };
        let stdout = serde_json::to_string(&hosted.transcript).expect("bytes serialize");
        let envelope = format!(
            "{{\"schema\":\"semaprax.single-file-run.v1\",\"fuel\":{{\"steps_used\":{},\"max_steps\":{}}},\"outcome\":{outcome},\"stdout\":{stdout}}}",
            hosted.evaluation.steps_used, hosted.evaluation.max_steps
        );
        if envelope.len() > options.max_bytes {
            return Err(report(
                &[Diagnostic::io(
                    "SPX-F104",
                    "single-file run output exceeds the max-bytes budget; refusing to truncate",
                )],
                true,
            ));
        }
        println!("{envelope}");
    }
    match hosted.evaluation.outcome {
        ResolvedEvaluationOutcome::ReturnedI64(value) => {
            if !json {
                std::io::stdout()
                    .write_all(&hosted.transcript)
                    .map_err(|error| {
                        report(
                            &[Diagnostic::io(
                                "SPX-I101",
                                format!("cannot write stdout: {error}"),
                            )],
                            false,
                        )
                    })?;
                println!("{value}");
            }
            Ok(())
        }
        ResolvedEvaluationOutcome::LanguageFailure(status) => {
            if !json {
                let (sentence, meaning) =
                    single_file_meaning(status.domain_id(), u64::from(status.code()), &detail);
                eprint!(
                    "{sentence}single-file execution failed with language status {}{meaning}\n{detail}",
                    status.to_json(),
                );
            }
            Err(1)
        }
        ResolvedEvaluationOutcome::FuelExhausted => {
            if !json {
                eprintln!(
                    "{}",
                    cli::step_budget::refusal("single-file", hosted.evaluation.max_steps, needed)
                );
            }
            Err(1)
        }
        ResolvedEvaluationOutcome::CallDepthExceeded => {
            if !json {
                eprintln!(
                    "{}",
                    interpreter::call_depth_refusal("single-file execution")
                );
            }
            Err(1)
        }
        ResolvedEvaluationOutcome::GuardError(detail) => {
            Err(report(&[Diagnostic::io("SPX-F105", detail)], json))
        }
    }
}

pub(super) fn report(errors: &[Diagnostic], json: bool) -> u8 {
    report_all(errors, json);
    1
}

pub(super) fn report_all(errors: &[Diagnostic], json: bool) {
    use semaprax::diagnostic::writer::{write_lines, IoWriter};
    if errors.is_empty() {
        return;
    }
    if json {
        let stdout = std::io::stdout();
        let mut stream = stdout.lock();
        let mut output = IoWriter::new(&mut stream);
        let _ = write_lines(&mut output, errors, true);
    } else {
        let stderr = std::io::stderr();
        let mut stream = stderr.lock();
        let mut output = IoWriter::new(&mut stream);
        let _ = write_lines(&mut output, errors, false);
    }
}

/// `assurance-policy`/`assurance-diff`/`assurance-manifest`: all three
/// generate one or two Assurance Manifest v1 envelopes (#183/#214,
/// standalone, `main`-requiring, exactly like
/// `capability-manifest`/`region-report`) from real source files;
/// `assurance-manifest` prints the envelope itself, the other two evaluate
/// the named Assurance Policy v1 profile over it and print that instead.
/// Sharing one function keeps the dispatch table's three `CommandId`
/// variants on a single match arm.
pub(super) fn run_assurance(
    command_id: super::cli::help::CommandId,
    args: &[String],
) -> Result<(), u8> {
    use super::cli::help::CommandId;
    use semaprax::{assurance_manifest, assurance_policy};
    if command_id == CommandId::AssuranceManifest {
        let path = required_path(args, 1)?;
        let options = assurance_manifest_options(args)?;
        let envelope = assurance_manifest::generate(&path, &options)
            .map_err(|errors| report(&errors, false))?;
        println!("{envelope}");
        return Ok(());
    }
    if command_id == CommandId::AssuranceDiff {
        let base_path = required_path(args, 1)?;
        let candidate_path = required_path(args, 2)?;
        let (options, profile, as_of, strict) = assurance_diff_options(args)?;
        let policy_report = assurance_policy::evaluate_source_delta(
            &base_path,
            &candidate_path,
            &options,
            as_of.as_deref(),
            profile,
        )
        .map_err(|errors| report(&errors, false))?;
        print!("{policy_report}");
        // Anything but an explicit pass fails the opt-in strict exit code.
        let passed = serde_json::from_str::<serde_json::Value>(&policy_report)
            .is_ok_and(|report| report["ci_status"] == "pass");
        return if strict && !passed { Err(1) } else { Ok(()) };
    }
    let path = required_path(args, 1)?;
    let (options, profile) = assurance_policy_options(args)?;
    let envelope =
        assurance_manifest::generate(&path, &options).map_err(|errors| report(&errors, false))?;
    let policy_report =
        assurance_policy::evaluate(&envelope, profile).map_err(|error| report(&[error], false))?;
    print!("{policy_report}");
    Ok(())
}

/// Project assurance authenticates the manifest as a multi-module Project
/// before deriving the same bounded assurance facts and optional architecture
/// claims over that one retained revision.
pub(super) fn run_project_assurance(args: &[String]) -> Result<(), u8> {
    use semaprax::assurance_manifest::project as project_assurance;

    let manifest = required_path(args, 1)?;
    if args
        .get(2)
        .is_some_and(|s| matches!(s.as_str(), "--goal-catalog" | "--goals"))
    {
        return project_goals::run(&manifest, &args[2..]);
    }
    let options = project_assurance_manifest_options(args)?;
    let envelope = project_assurance::generate(&manifest, &options)
        .map_err(|errors| report(&errors, false))?;
    print!("{envelope}");
    Ok(())
}

/// One plain sentence ahead of the status of a failed run: what failed and,
/// where the detail has it, the place. The status and the detail follow it
/// unchanged. The generated C `main` prints the same sentence without a
/// place (`native_scalar_runtime/public_failure.c`, `spx_failure_meaning`).
pub(super) fn failure_sentence(domain: &str, code: u64, detail: &str) -> String {
    let meaning = status_meaning(domain, code);
    let Some(what) = (meaning.strip_prefix(" (")).and_then(|rest| rest.strip_suffix(')')) else {
        return String::new();
    };
    let place = (detail.lines())
        .find_map(|line| line.strip_prefix("  source: "))
        .map_or_else(String::new, |source| format!(" at {source}"));
    format!("error: {what}{place}\n")
}

/// The sentence and the reading of a failed single-file run. Its output limit
/// is the profile's own (`source_command::OUTPUT_BYTES`), which the shared
/// table below does not state.
fn single_file_meaning(domain: &str, code: u64, detail: &str) -> (String, String) {
    let sentence = failure_sentence(domain, code, detail);
    let meaning = status_meaning(domain, code);
    if (domain, code) != ("semaprax.command-output.v1", 1) {
        return (sentence, meaning.to_owned());
    }
    let own = semaprax::source_command::OUTPUT_MEANING;
    (format!("error: {own}\n"), format!(" ({own})"))
}

/// A plain-language reading of a compiler-owned failure status, so a reader
/// does not need the status registry to learn that `arithmetic.v1/4` is a
/// division by zero.
pub(super) fn status_meaning(domain: &str, code: u64) -> &'static str {
    match (domain, code) {
        ("semaprax.arithmetic.v1", 1) => " (addition overflow)",
        ("semaprax.arithmetic.v1", 2) => " (subtraction overflow)",
        ("semaprax.arithmetic.v1", 3) => " (multiplication overflow)",
        ("semaprax.arithmetic.v1", 4) => " (division by zero)",
        ("semaprax.arithmetic.v1", 5) => " (division overflow)",
        ("semaprax.arithmetic.v1", 6) => " (remainder by zero)",
        ("semaprax.arithmetic.v1", 7) => " (remainder overflow)",
        ("semaprax.arithmetic.v1", 8) => " (negation overflow)",
        ("semaprax.contract.v1", 1) => " (a `requires` precondition was false)",
        ("semaprax.contract.v1", 2) => " (an `ensures` postcondition was false)",
        // The generated C says the same (`public_failure.c`).
        ("semaprax.vec.v1", 1) => {
            " (vec_push beyond capacity: the vector is full; `vec_reserve_exact` or a larger `vec_with_capacity` makes room, and `v.push(x)` on a `let mut v` makes it itself up to 16777216 scalars or 1048576 texts)"
        }
        ("semaprax.vec.v1", 2) => " (vector index out of bounds)",
        ("semaprax.vec.v1", 3) => {
            " (vector allocation failure: no memory, or a capacity over the limit of 16777216 scalars, 1048576 texts or 8192 byte strings or rows)"
        }
        ("semaprax.map.v1" | "semaprax.map.v2", 1) => {
            " (a new key in a map or set that is full; create it with a larger capacity)"
        }
        ("semaprax.map.v1", 3) => " (a `Map<string, i64>` holds at most 1048576 entries)",
        ("semaprax.map.v2", 3) => {
            " (a set, or a map other than `Map<string, i64>`, holds at most 65536 entries)"
        }
        ("semaprax.box.v1", 1) => " (box allocation failure)",
        ("semaprax.allocation.v1", 1) => " (the host has no memory for a value)",
        ("semaprax.runtime.v1", 2) => " (a List holds at most 8192 items)",
        ("semaprax.runtime.v1", 3) => " (a joined text holds at most 16777216 bytes)",
        ("semaprax.text.v1", 1) => " (text offset or index out of range)",
        ("semaprax.text.v1", 2) => " (text slice bound splits a UTF-8 character)",
        ("semaprax.text.v1", 3) => " (file text is not valid UTF-8)",
        ("semaprax.convert.v1", 1) => " (conversion out of range)",
        ("semaprax.convert.v1", 2) => " (conversion of NaN)",
        ("semaprax.command-output.v1", 1) => {
            " (one run may write at most 65536 bytes to stdout and stderr together)"
        }
        ("semaprax.string-format.v1", 1) => " (checked literal formatting failed)",
        ("semaprax.filesystem.v1", 1) => " (invalid relative file path)",
        ("semaprax.filesystem.v1", 2) => " (file not found)",
        ("semaprax.filesystem.v1", 4) => {
            " (file too large or too many file operations; file_read_text takes 1048576 bytes a file, one run 64 operations)"
        }
        ("semaprax.filesystem.v1", 5) => " (file I/O failure)",
        ("semaprax.filesystem.v1", 6) => " (file access denied)",
        ("semaprax.filesystem.v1", 7) => " (not a regular file)",
        _ => "",
    }
}

/// `webapp <file> [-o|--output dir] [--title text]`: project a verified module into a
/// generated full-stack web application (Web Application Projection v1).
pub(super) fn webapp_command(args: &[String]) -> Result<(), u8> {
    let mut source = None;
    let mut output = None;
    let mut title = None;
    let mut api = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-o" | "--output" if output.is_none() && index + 1 < args.len() => {
                output = Some(PathBuf::from(&args[index + 1]));
                index += 1;
            }
            "--title" if title.is_none() && index + 1 < args.len() => {
                title = Some(args[index + 1].clone());
                index += 1;
            }
            "--api" if !api => api = true,
            option if option.starts_with('-') || source.is_some() => {
                eprintln!("unknown or repeated webapp option `{option}`");
                return Err(2);
            }
            path => source = Some(PathBuf::from(path)),
        }
        index += 1;
    }
    let Some(source) = source else {
        eprintln!("usage: semaprax webapp <file> [-o|--output dir] [--title text] [--api]");
        return Err(2);
    };
    let mut options = semaprax::webapp::ProjectionOptions::default();
    if let Some(title) = title {
        options = options
            .with_title(title)
            .map_err(|error| report(&[error], false))?;
    }
    let projection = semaprax::webapp::generate_with_options(&source, &options)
        .map_err(|errors| report(&errors, false))?;
    if api {
        print!("{}", projection.api);
        return Ok(());
    }
    let output = output.unwrap_or_else(|| PathBuf::from("webapp"));
    semaprax::webapp::write(&output, &projection).map_err(|error| report(&[error], false))?;
    println!(
        "webapp {} -> {}: {}\nrun: node {}",
        source.display(),
        output.display(),
        projection.counts.summary(),
        output.join("server.mjs").display()
    );
    Ok(())
}

/// Already parsed options; route selection precedes ordinary checking/loading.
pub(super) fn run_fused_source(
    path: &Path,
    options: &cli::execution::ExecutionOptions,
) -> Result<(), u8> {
    fused_profile::run(path, options)
}

/// Opaque initial fields borrow their captured invocation; output remains
/// ordinary stdout/stderr IO. No implicit compatibility Vec is requested.
pub(super) fn report_workspace(
    failure: &semaprax::workspace_report::WorkspaceReportFailure,
    json: bool,
) -> u8 {
    use semaprax::diagnostic::writer::IoWriter;
    if json {
        let stdout = std::io::stdout();
        let mut stream = stdout.lock();
        let _ = failure.write_lines(&mut IoWriter::new(&mut stream), true);
    } else {
        let stderr = std::io::stderr();
        let mut stream = stderr.lock();
        let _ = failure.write_lines(&mut IoWriter::new(&mut stream), false);
    }
    1
}
