//! `check`, `run` and `build --target native` for a Project whose `main` is an
//! ordinary program (`docs/PROJECT-PROGRAM-V1.md`). `ProjectProgram` joins and
//! verifies the modules; from there on this is the pipeline of a single file.

use super::*;
use semaprax::interpreter::source_entry::{interpret_linked, CheckedSource, EnvelopeUse};
use semaprax::project::ProjectProgram;

/// The commands that take such a Project, for a command that does not.
const ACCEPTED: &str = "this Project runs as one program: `semaprax check`, `semaprax run`, \
     `semaprax run --native` and `semaprax build --target native` accept it";

/// `check` after the ordinary link gave `errors`.
pub(super) fn check(manifest: &Path, errors: Vec<Diagnostic>, json: bool) -> Result<(), u8> {
    let linked =
        ProjectProgram::after_refusal(manifest, errors).map_err(|errors| report(&errors, json))?;
    report_all(linked.warnings(), json);
    // `verified` alone would read as if no clause were known false.
    let refuted = lint::file_refutations(&linked.program().path, linked.text(), linked.whole());
    report_all(&linked.locate(refuted), json);
    if json {
        println!(
            "{{\"status\":\"verified\",\"name\":{},\"revision\":{}}}",
            semaprax::diagnostic::quote_json(linked.name()),
            semaprax::diagnostic::quote_json(linked.revision())
        );
    } else {
        println!("verified project {} ({})", linked.name(), linked.revision());
    }
    Ok(())
}

/// `run` after the ordinary link gave `errors`.
pub(in super::super) fn run_after_refusal(
    manifest: &Path,
    errors: Vec<Diagnostic>,
    options: &cli::execution::ExecutionOptions,
) -> Result<(), u8> {
    let linked = ProjectProgram::after_refusal(manifest, errors)
        .map_err(|errors| report(&errors, options.json))?;
    run(&linked, options)
}

/// `run` with `--native`, a flag that grants, or arguments. Only a program
/// takes these, so the Project is linked as one even where the scalar profile
/// would link it.
pub(super) fn run_with_program_options(
    manifest: &Path,
    options: &cli::execution::ExecutionOptions,
) -> Result<(), u8> {
    let linked = ProjectProgram::load(manifest).map_err(|errors| {
        let errors = cli::manifest_hint::hint_missing_manifest(errors, manifest);
        report(&errors, options.json)
    })?;
    run(&linked, options)
}

fn run(linked: &ProjectProgram, options: &cli::execution::ExecutionOptions) -> Result<(), u8> {
    let program = linked.program();
    let path = Path::new(&program.path);
    let names = ProgramRun {
        subject: "project",
        path,
        locate: &|errors| linked.locate(errors),
        detail: &|failure| {
            let place = |line| linked.place(line);
            linked.authored(&contract_detail::placed(linked.text(), failure, &place))
        },
    };
    let checked = CheckedSource {
        program,
        text: linked.text(),
    };
    if options.native {
        return run_native_program(
            &names,
            program,
            &options.arguments,
            &options.grants,
            |entry, limits| {
                interpret_linked(
                    path,
                    checked,
                    entry,
                    limits,
                    Some(native_fault::REPLAY_TEXT_BYTES),
                    EnvelopeUse::OutcomeOnly,
                )
            },
        );
    }
    let limits = run_limits(options)?;
    run_interpreted_program(
        &names,
        program,
        options,
        &limits,
        |entry, limits, envelope_use| {
            interpret_linked(path, checked, entry, limits, None, envelope_use)
        },
    )
}

/// `build --target native` after the ordinary link gave `errors`. The output
/// has the name and the place of any other native Project output.
pub(in super::super) fn build_native_after_refusal(
    manifest: &Path,
    errors: Vec<Diagnostic>,
    options: &cli::build::BuildOptions,
) -> Result<(), u8> {
    let refused = |error: Diagnostic| report(&[error], options.json);
    let linked = ProjectProgram::after_refusal(manifest, errors)
        .map_err(|errors| report(&errors, options.json))?;
    let c_source = native_source(linked.program())
        .map_err(|error| report(&linked.locate(vec![error]), options.json))?;
    let output = with_native_executable_suffix(options.output.clone().unwrap_or_else(|| {
        linked.root().join(format!(
            "{}-out{}",
            linked.name(),
            std::env::consts::EXE_SUFFIX
        ))
    }));
    let mut parent = options
        .output
        .as_ref()
        .map(|_| cli::build::ProjectOutputParent::prepare(&output))
        .transpose()
        .map_err(refused)?;
    let destination = cli::build::SourceNativeOutput::prepare(&output).map_err(refused)?;
    publish_native_source(&c_source, destination, options.json)?;
    if let Some(parent) = &mut parent {
        parent.retain().map_err(refused)?;
    }
    cli::project_runtime::report_build_success(
        "native",
        project::ProjectProfile::ScalarV1,
        &output,
        options.json,
    );
    Ok(())
}

/// `errors` of a command that takes no such Project. Where the modules do join
/// into one program, a refusal of the scalar profile says which commands run it.
pub(in super::super) fn explain_refusal(
    manifest: &Path,
    errors: Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    if !ProjectProgram::may_follow(&errors)
        || ProjectProgram::after_refusal(manifest, errors.clone()).is_err()
    {
        return errors;
    }
    errors
        .into_iter()
        .map(|mut error| {
            error.help = Some(match error.help.take() {
                Some(help) => format!("{help}; {ACCEPTED}"),
                None => ACCEPTED.to_owned(),
            });
            error
        })
        .collect()
}
