//! `check <file|project> --contract-verdict`: compose check, tests, property
//! samples and, for a Project, `lock --verify` without writing anything.
use super::{checked_with_text, cli, lint, project, report, report_workspace};
use semaprax::hir;
use semaprax::project::{source_contract_verdict, ProjectContractVerdict};
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: &str =
    "check requires <file|project> --contract-verdict [--include-dependencies] [--json]";

pub(crate) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| s == "--contract-verdict")
}

struct Request {
    path: PathBuf,
    json: bool,
    dependencies: bool,
}

fn request(args: &[String]) -> Option<Request> {
    let [_, input, _, options @ ..] = args else {
        return None;
    };
    if input.is_empty() || input.starts_with('-') {
        return None;
    }
    let mut request = Request {
        path: cli::project::resolve_positional(PathBuf::from(input)),
        json: false,
        dependencies: false,
    };
    for option in options {
        let flag = match option.as_str() {
            "--json" => &mut request.json,
            "--include-dependencies" => &mut request.dependencies,
            _ => return None,
        };
        if std::mem::replace(flag, true) {
            return None;
        }
    }
    // A single file has no dependencies.
    let project = cli::project::is_project_manifest(&request.path);
    (project || !request.dependencies).then_some(request)
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let request = request(args).ok_or_else(|| {
        eprintln!("{USAGE}");
        2u8
    })?;
    let verdict = if cli::project::is_project_manifest(&request.path) {
        of_project(&request)?
    } else {
        of_source(&request.path, request.json)?
    };
    let mut out = std::io::stdout().lock();
    if request.json {
        writeln!(out, "{}", verdict.json)
    } else {
        write!(out, "{}", verdict.text)
    }
    .and_then(|()| out.flush())
    .map_err(|_| 1u8)?;
    if verdict.passed {
        Ok(())
    } else {
        Err(1)
    }
}

fn of_project(request: &Request) -> Result<ProjectContractVerdict, u8> {
    let path = &request.path;
    project::with_authenticated_project_reporting(
        path,
        |snapshot| {
            let lock = cli::project_lock::status(snapshot);
            snapshot.check()?;
            let revision = snapshot.retain_revision();
            let decided = lint::proved_clauses(&revision, request.dependencies)?;
            let unjudged = if request.dependencies {
                Default::default()
            } else {
                lint::dependencies(&revision)
            };
            revision.contract_verdict(lock, &decided, &unjudged)
        },
        |errors| cli::manifest_hint::hint_missing_manifest(errors, path),
    )
    .map_err(|failure| report_workspace(&failure, request.json))
}

/// The same checks as `check <file>`, then the clauses of that file.
fn of_source(path: &Path, json: bool) -> Result<ProjectContractVerdict, u8> {
    let (program, text) = checked_with_text(path, json)?;
    let resolved = hir::resolve(&program).map_err(|errors| report(&errors, json))?;
    let name = path.to_string_lossy();
    let decided = lint::file_clauses(&name, &resolved);
    Ok(source_contract_verdict(
        &name, &text, &program, &resolved, &decided,
    ))
}
