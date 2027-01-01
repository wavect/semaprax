//! `check`, `run`, `test` and `build --target native` or `web` for a Project whose
//! `main` is an ordinary program (`docs/PROJECT-PROGRAM-V1.md`). `ProjectProgram` joins and
//! verifies the modules; from there on this is the pipeline of a single file.

use super::*;
use semaprax::interpreter::source_entry::{interpret_linked, CheckedSource, EnvelopeUse};
use semaprax::project::ProjectProgram;

/// The commands that take such a Project, for a command that does not.
const ACCEPTED: &str = "this Project runs as one program: `semaprax check`, `semaprax run`, \
     `semaprax run --native`, `semaprax test`, `semaprax build --target native` and \
     `semaprax build --target web` accept it; the web package is a directory that a browser and \
     Node.js load, and another package format takes only modules that the scalar contract links \
     or a `profile` admits";

/// What the page of a program can give it.
const PAGE_EFFECTS: &str = "the web package of a program has its output, arguments, standard \
     input, environment, files to read and time: the modules may permit `clock.read`, `fs.read`, \
     `process.args.read`, `process.environment.read`, `process.stderr.write`, \
     `process.stdin.read` and `process.stdout.write`; with another effect use `semaprax run` or \
     `semaprax build --target native`";

/// `check` after the ordinary link gave `errors`.
pub(super) fn check(manifest: &Path, errors: Vec<Diagnostic>, json: bool) -> Result<(), u8> {
    let (linked, refuted) = ProjectProgram::with_after_refusal(manifest, errors, |linked| {
        let refuted = lint::joined_refutations(&linked);
        Ok((linked, refuted))
    })
    .map_err(|errors| report(&errors, json))?;
    publish_diagnostics(linked.warnings(), json).map_err(lost_report)?;
    publish_diagnostics(&refuted, json).map_err(lost_report)?;
    if json {
        publish_line(format_args!(
            "{{\"status\":\"verified\",\"name\":{},\"revision\":{}}}",
            semaprax::diagnostic::quote_json(linked.name()),
            semaprax::diagnostic::quote_json(linked.revision())
        ))
        .map_err(lost_report)?;
    } else {
        publish_line(format_args!(
            "verified project {} ({})",
            linked.name(),
            linked.revision()
        ))
        .map_err(lost_report)?;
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
        emitted: &|c_source| linked.authored_c(&c_source),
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

/// `test` after the ordinary link gave `errors`: the `main` of the test module
/// and the cases and laws of every module, reported as those of a single file.
pub(in super::super) fn test_after_refusal(
    manifest: &Path,
    errors: Vec<Diagnostic>,
    options: &cli::execution::ExecutionOptions,
) -> Result<(), u8> {
    let refused = |errors: Vec<Diagnostic>| report(&errors, options.json);
    if options
        .native_test
        .is_some_and(|limits| limits.collection_record_pure)
    {
        return Err(refused(errors));
    }
    let linked = if ProjectProgram::may_follow(&errors) {
        ProjectProgram::after_refusal(manifest, errors)
    } else {
        ProjectProgram::load(manifest).map_err(|_| errors)
    }
    .map_err(refused)?;
    if options.coverage {
        return Err(refused(vec![Diagnostic::io(
            "SPX-F118",
            "a Project that runs as one program has no coverage report",
        )
        .with_help("run `semaprax test` without --coverage")]));
    }
    if let Some(selection) = &options.test_selection {
        if selection.affected_by.is_empty() {
            return test_selected(&linked, selection, options);
        }
        linked
            .require_affected(&selection.affected_by, selection.revision.as_deref())
            .map_err(refused)?;
        eprintln!(
            "affected: the whole suite runs and 0 test cases are left out: reachability is not \
             tracked in a Project that runs as one program"
        );
    }
    let tests = linked.tests().map_err(refused)?;
    let mut laws = Vec::new();
    if options.native_test.is_none() {
        laws = linked.sample_laws();
        let whole = semaprax::project::CheckedModule::from(linked.whole());
        lint::prove_laws(vec![whole], &mut laws);
        declared_tests::require_decisions(&mut laws, options);
    } else if linked.declares_laws() {
        eprintln!("note: the laws of this Project are sampled only without --target");
    }
    if tests.is_empty() && laws.is_empty() {
        eprintln!(
            "this Project has no `fn test_<name>()` without parameters, no `law` and \
             no `main` in its test module"
        );
        return Err(1);
    }
    let finished = declared_tests::run(
        linked.whole(),
        Some(linked.joined()),
        tests,
        options.max_steps,
        options.native_test,
        linked.root(),
        |failure| {
            let place = |line| linked.place(line);
            linked.authored(&contract_detail::placed(
                linked.text(),
                Some(failure),
                &place,
            ))
        },
    )
    .map_err(|errors| refused(linked.locate(errors)))?;
    declared_tests::publish(&finished, &laws, options)
}

/// `test --list` and `test --case`.
fn test_selected(
    linked: &ProjectProgram,
    selection: &cli::execution::TestSelection,
    options: &cli::execution::ExecutionOptions,
) -> Result<(), u8> {
    let max_bytes = options
        .max_bytes
        .unwrap_or_else(|| project::ProjectExecutionOptions::default().max_bytes);
    let mut decisions = selection
        .decisions
        .then(cli::project_runtime::Decisions::default);
    let selected = linked.select_test_cases_with_laws(
        &selection.cases,
        selection.revision.as_deref(),
        max_bytes,
        options.max_steps,
        |program, laws| {
            let whole = semaprax::project::CheckedModule::from(program.whole());
            lint::prove_laws(vec![whole], laws);
            if let Some(decisions) = &mut decisions {
                decisions.record(laws);
            }
        },
    );
    let (output, passed) = selected
        .and_then(|(output, passed)| {
            if !(selection.brief || selection.lines || options.summary) {
                return Ok((output, passed));
            }
            cli::project_runtime::project_selection(
                &output,
                max_bytes,
                selection.lines,
                options.summary,
                decisions.as_ref(),
            )
            .map(|output| (output, passed))
        })
        .map_err(|errors| report(&errors, options.json))?;
    if !output.is_empty() {
        println!("{output}");
    }
    if passed == Some(false) {
        Err(1)
    } else {
        Ok(())
    }
}

/// Whether `errors` of an ordinary Project build are ones after which the
/// Project may build as one program. A `yield` stops a build also where neither
/// `main` nor an export reaches it, and only the joined program can leave it out.
pub(in super::super) fn may_join(errors: &[Diagnostic]) -> bool {
    ProjectProgram::may_follow(errors)
        || matches!(errors, [error] if matches!(error.code, "SPX-B116" | "SPX-W126"))
}

/// The Project as one program after the ordinary build gave `errors`.
fn joined(manifest: &Path, errors: Vec<Diagnostic>) -> Result<ProjectProgram, Vec<Diagnostic>> {
    if ProjectProgram::may_follow(&errors) {
        return ProjectProgram::after_refusal(manifest, errors);
    }
    let Ok(linked) = ProjectProgram::load(manifest) else {
        return Err(errors);
    };
    let exports = linked.web_exports().map_or(&[][..], |(_, ids)| ids);
    if project::without_unreached(linked.program(), exports).is_none() {
        return Err(errors);
    }
    Ok(linked)
}

/// `build --target native` after the ordinary link gave `errors`. The output
/// has the name and the place of any other native Project output.
pub(in super::super) fn build_native_after_refusal(
    manifest: &Path,
    errors: Vec<Diagnostic>,
    options: &cli::build::BuildOptions,
) -> Result<(), u8> {
    let refused = |error: Diagnostic| report(&[error], options.json);
    let linked = joined(manifest, errors).map_err(|errors| report(&errors, options.json))?;
    clock::unsupported(linked.program(), options.json)?;
    let c_source = or_what_main_reaches(linked.program(), verified_native::native_source_of)
        .map(|c_source| linked.authored_c(&c_source))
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
    let destination =
        cli::build::SourceNativeOutput::prepare_for("project", &output).map_err(refused)?;
    publish_native_source(&c_source, destination, options.json, false)?;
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

/// `build --target web` after the ordinary link gave `errors`. The package is
/// that of a single file: the page of the program where the manifest exports only
/// `main`, or else the bindings of the functions that it names under `web`.
pub(in super::super) fn build_web_after_refusal(
    manifest: &Path,
    errors: Vec<Diagnostic>,
    options: &cli::build::BuildOptions,
) -> Result<(), u8> {
    let refused = |error: Diagnostic| report(&[error], options.json);
    let linked = joined(manifest, errors).map_err(|errors| report(&errors, options.json))?;
    clock::unsupported(linked.program(), options.json)?;
    let output = options
        .output
        .clone()
        .unwrap_or_else(|| linked.root().join(format!("{}-web", linked.name())));
    let mut parent = options
        .output
        .as_ref()
        .map(|_| cli::build::ProjectOutputParent::prepare(&output))
        .transpose()
        .map_err(refused)?;
    let exports = linked.web_exports();
    let built = match &exports {
        None => web_package(linked.program(), &output, &[]),
        Some((reached, ids)) => web_package(reached, &output, ids),
    };
    built.map_err(|error| {
        let error = explain_web(error, exports.is_some());
        report(&linked.locate(vec![error]), options.json)
    })?;
    if let Some(parent) = &mut parent {
        parent.retain().map_err(refused)?;
    }
    cli::project_runtime::report_build_success(
        &options.target,
        project::ProjectProfile::ScalarV1,
        &output,
        options.json,
    );
    Ok(())
}

/// `error` of a Web builder with a help for a Project. The help of a refused
/// effect names options that only a file has.
fn explain_web(mut error: Diagnostic, exports: bool) -> Diagnostic {
    let effect = matches!(error.code, "SPX-W114" | "SPX-W116")
        && error.message.starts_with("this WebAssembly package ");
    if effect && !exports {
        return error.with_help(PAGE_EFFECTS);
    }
    if !exports || !effect && error.code != "SPX-W115" {
        return error;
    }
    let page = "keep functions under `web` and their helpers pure. Build text locally and pass only scalars. With \
         only the identity of `main` there, the web package runs the whole program";
    let help = match error.help.take() {
        Some(help) if !effect => format!("{help}; {page}"),
        _ => page.to_owned(),
    };
    error.with_help(help)
}

/// A refusal of the Project linker in the terms of the sources. Its own text
/// belongs to the linker, whose copies are compared with each other.
fn in_plain_words(mut error: Diagnostic) -> Diagnostic {
    let named = error.message.split('`').nth(1).unwrap_or_default();
    let ends = |text: &str| error.message.ends_with(text);
    let message = if ends("declares capabilities outside the selected project linker profile") {
        format!("module `{named}` has a `permit` for an effect that this package does not take")
    } else if ends("is outside the shared record/variant target profile") {
        format!(
            "type `{named}` cannot be in this package, which takes records, classes and variants \
             but no resource"
        )
    } else if ends("nested-outcome.v1 profile") {
        "a variant that holds a record with texts, bytes or lists cannot be in this package; only \
         a Project with the profile `language-command-io.nested-outcome.v1` takes it"
            .to_owned()
    } else if ends("exceeds its independently bounded nominal profile") {
        "a type that the modules share holds too many other types, or lists of them, for this \
         package"
            .to_owned()
    } else if ends("has a signature outside the selected profile") {
        format!("function `{named}` takes or returns a type that this package does not take")
    } else if ends("does not admit `use type` imports") {
        "a type that one module imports from another is not one that this package takes".to_owned()
    } else if error
        .message
        .starts_with("type target must be an admitted nongeneric value type")
    {
        "a module cannot import this type: it is generic, or holds a borrowed or nested value"
            .to_owned()
    } else {
        return error;
    };
    error.message = message.into();
    error
}

/// `errors` of a command that takes no such Project. Where the modules do join
/// into one program, a refusal of the scalar profile says which commands run it.
pub(in super::super) fn explain_refusal(
    manifest: &Path,
    errors: Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    let joins = ProjectProgram::may_follow(&errors)
        && ProjectProgram::after_refusal(manifest, errors.clone()).is_ok();
    let errors = errors.into_iter().map(in_plain_words).collect::<Vec<_>>();
    if !joins {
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
