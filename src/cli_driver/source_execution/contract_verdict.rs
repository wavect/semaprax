//! `check <file|project> --contract-verdict`: compose check, tests, property
//! samples and, for a Project, `lock --verify` without writing anything.
use super::{checked_with_text, cli, lint, project, report, report_workspace};
use semaprax::hir;
use semaprax::project::{source_contract_verdict, ProjectContractVerdict};
use semaprax::proof_export::contract::{certify_contracts, CertifiedSource};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: &str =
    "check requires <file|project> --contract-verdict [--include-dependencies] [--json]";

pub(crate) fn selected(args: &[String]) -> bool {
    args.get(2)
        .is_some_and(|s| s == "--contract-verdict" || s == "--emit-certificate")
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
    if args.get(2).is_some_and(|s| s == "--emit-certificate") {
        return emit(args);
    }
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

/// The certificates of every clause of the input that the rule shows, on
/// standard output; the caller decides where they are kept.
fn emit(args: &[String]) -> Result<(), u8> {
    let request = request(args)
        .filter(|request| !request.json && !request.dependencies)
        .ok_or_else(|| {
            eprintln!("check requires <file|project> --emit-certificate");
            2u8
        })?;
    let file = with_checked(&request.path, |functions, _| certify_contracts(functions))?;
    let mut out = std::io::stdout().lock();
    write!(out, "{file}")
        .and_then(|()| out.flush())
        .map_err(|_| 1u8)
}

/// Every checked function of the input with its source text, and the ids of
/// those in sources that the Project's manifest does not list.
fn with_checked<T>(
    path: &Path,
    work: impl FnOnce(&[CertifiedSource<'_>], &BTreeSet<&str>) -> T,
) -> Result<T, u8> {
    if !cli::project::is_project_manifest(path) {
        let (program, text) = checked_with_text(path, false)?;
        let resolved = hir::resolve(&program).map_err(|errors| report(&errors, false))?;
        let functions: Vec<_> = resolved
            .functions
            .iter()
            .map(|function| CertifiedSource {
                text: &text,
                function,
            })
            .collect();
        return Ok(work(&functions, &BTreeSet::new()));
    }
    project::with_authenticated_project_reporting(
        path,
        |snapshot| {
            snapshot.check()?;
            let revision = snapshot.retain_revision();
            let dependencies = lint::dependencies(&revision);
            let checked = revision.whole_checked_modules()?;
            let modules = checked.modules();
            let mut functions = Vec::new();
            let mut unlisted = BTreeSet::new();
            for module in &modules {
                let mut sources = revision.sources().iter();
                let Some(source) = sources.find(|source| source.path() == module.path) else {
                    continue;
                };
                for &function in &module.functions {
                    if dependencies.contains(module.path) {
                        unlisted.insert(function.id.as_str());
                    }
                    functions.push(CertifiedSource {
                        text: source.source(),
                        function,
                    });
                }
            }
            Ok(work(&functions, &unlisted))
        },
        |errors| cli::manifest_hint::hint_missing_manifest(errors, path),
    )
    .map_err(|failure| report_workspace(&failure, false))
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
