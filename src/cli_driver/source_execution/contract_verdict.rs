//! `check <file|project> --contract-verdict`: compose check, tests, property
//! samples and, for a Project, `lock --verify` without writing anything.
use super::{checked_with_text, cli, lint, project, report, report_workspace};
use semaprax::hir;
use semaprax::project::{
    source_contract_verdict, CheckedModule, ProjectContractVerdict, ProjectDecidedClauses,
};
use semaprax::proof_export::contract::{
    certified_sources, certify_contracts, replay_contract_certificates, CertificateClause,
    CertifiedSource, ProvedClause, CONTRACT_CERTIFICATE_FILE, CONTRACT_CERTIFICATE_PREMISES,
    CONTRACT_CERTIFICATE_SCOPE, MAX_CONTRACT_CERTIFICATE_BYTES,
};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: &str = concat!(
    "check requires <file|project> --contract-verdict ",
    "[--include-dependencies] [--require-proof] [--json]"
);

pub(crate) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| {
        s == "--contract-verdict" || s == "--emit-certificate" || s == "--replay-only"
    })
}

struct Request {
    path: PathBuf,
    json: bool,
    dependencies: bool,
    require_proof: bool,
}

fn request(args: &[String]) -> Option<Request> {
    let [_, input, mode, options @ ..] = args else {
        return None;
    };
    if input.is_empty() || input.starts_with('-') {
        return None;
    }
    let mut request = Request {
        path: cli::project::resolve_positional(PathBuf::from(input)),
        json: false,
        dependencies: false,
        require_proof: false,
    };
    for option in options {
        let flag = match option.as_str() {
            "--json" => &mut request.json,
            "--include-dependencies" => &mut request.dependencies,
            "--require-proof" if mode == "--contract-verdict" => &mut request.require_proof,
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
    if args.get(2).is_some_and(|s| s == "--replay-only") {
        return replay_only(args);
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
    if verdict.passed && (!request.require_proof || proved(&verdict.json)) {
        Ok(())
    } else {
        Err(1)
    }
}

// Read only the top-level decision of this same run. Evidence and clause text
// may contain arbitrary verdict words. Reject an unexpected report shape.
fn proved(json: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Decision<'a> {
        schema: &'a str,
        verdict: &'a str,
    }
    serde_json::from_str::<Decision<'_>>(json).is_ok_and(|decision| {
        decision.schema == semaprax::project::PROJECT_CONTRACT_VERDICT_SCHEMA
            && decision.verdict == "proved"
    })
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
    let (file, left_out) = with_checked(&request.path, true, |functions, proved, _| {
        certify_contracts(functions, proved)
    })?;
    for left in &left_out {
        eprintln!(
            "no certificate: {} {}[{}], proved by {}: {}",
            left.proved.function,
            left.proved.phase,
            left.proved.clause,
            left.proved.rule,
            left.reason
        );
    }
    let mut out = std::io::stdout().lock();
    write!(out, "{file}")
        .and_then(|()| out.flush())
        .map_err(|_| 1u8)
}

/// The stored certificates and nothing else: every `ensures` without one that
/// replays is named, and then the exit status is 1.
fn replay_only(args: &[String]) -> Result<(), u8> {
    let request = request(args)
        .filter(|request| !request.dependencies)
        .ok_or_else(|| {
            eprintln!("check requires <file|project> --replay-only [--json]");
            2u8
        })?;
    let project = cli::project::is_project_manifest(&request.path);
    let path = if project {
        request.path.with_file_name(CONTRACT_CERTIFICATE_FILE)
    } else {
        let mut beside = request.path.clone().into_os_string();
        beside.push(".proof.json");
        PathBuf::from(beside)
    };
    let file = stored(&path).map_err(|message| {
        eprintln!("{message}");
        1u8
    })?;
    let outcome = with_checked(&request.path, false, |functions, _, unlisted| {
        replay_contract_certificates(&file, functions).map(|mut replayed| {
            let listed = |clause: &CertificateClause| !unlisted.contains(clause.function.as_str());
            replayed.without.retain(listed);
            replayed
        })
    })?;
    let replayed = outcome.map_err(|message| {
        eprintln!("{message}");
        1u8
    })?;
    let rows = |clauses: &[CertificateClause]| -> Vec<serde_json::Value> {
        let rows = clauses.iter();
        rows.map(|clause| {
            serde_json::json!({
                "function": clause.function,
                "clause": clause.clause,
                "text": clause.text,
                "assumes": clause.assumes,
            })
        })
        .collect()
    };
    let mut out = std::io::stdout().lock();
    let written = if request.json {
        let report = serde_json::json!({
            "schema": "semaprax.contract-replay.v1",
            "replayed": rows(&replayed.replayed),
            "without": rows(&replayed.without),
            "scope": CONTRACT_CERTIFICATE_SCOPE,
            "premises": CONTRACT_CERTIFICATE_PREMISES,
        });
        writeln!(out, "{report}")
    } else {
        let named = [
            ("replayed", &replayed.replayed),
            ("no certificate", &replayed.without),
        ];
        named
            .into_iter()
            .flat_map(|(state, clauses)| clauses.iter().map(move |clause| (state, clause)))
            .try_for_each(|(state, clause)| {
                writeln!(
                    out,
                    "{state}: {} ensures[{}] {}",
                    clause.function,
                    clause.clause,
                    semaprax::diagnostic::terminal_field(&clause.text)
                )?;
                let mut assumes = clause.assumes.iter();
                assumes.try_for_each(|premise| writeln!(out, "  assumes: {premise}"))
            })
            .and_then(|()| {
                writeln!(out, "scope: {CONTRACT_CERTIFICATE_SCOPE}")?;
                writeln!(out, "premises: {CONTRACT_CERTIFICATE_PREMISES}")
            })
    };
    written.and_then(|()| out.flush()).map_err(|_| 1u8)?;
    if replayed.without.is_empty() {
        Ok(())
    } else {
        Err(1)
    }
}

/// The stored certificate file; an absent one holds no certificates.
fn stored(path: &Path) -> Result<String, String> {
    let shown = semaprax::diagnostic::terminal_field(&path.to_string_lossy()).to_string();
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(certify_contracts(&[], &[]).0);
        }
        Ok(found) if found.is_file() && found.len() <= MAX_CONTRACT_CERTIFICATE_BYTES as u64 => {}
        _ => return Err(format!("{shown} must be a plain file of at most 1 MiB")),
    }
    std::fs::read_to_string(path).map_err(|error| format!("{shown} is not readable: {error}"))
}

/// The clauses of `modules` that `decided` calls proved: not refuted, and
/// resting on no unproved clause.
fn proved_of(modules: &[CheckedModule<'_>], decided: &ProjectDecidedClauses) -> Vec<ProvedClause> {
    let mut proved = Vec::new();
    for module in modules {
        for &function in &module.functions {
            let phases = [
                ("requires", &function.requires),
                ("ensures", &function.ensures),
            ];
            for (phase, clauses) in phases {
                for (index, clause) in clauses.iter().enumerate() {
                    let place = (module.path.to_owned(), clause.span.start, clause.span.end);
                    let Some(decision) = decided.get(&place) else {
                        continue;
                    };
                    if decision.witness.is_none() && decision.rests_on.is_empty() {
                        proved.push(ProvedClause {
                            function: function.id.as_str().to_owned(),
                            phase,
                            clause: index,
                            rule: decision.reasoning,
                        });
                    }
                }
            }
        }
    }
    proved
}

/// Every checked function of the input with its source text; with `judge`,
/// the clauses proved of them; and the ids of the functions in sources that
/// the Project's manifest does not list.
fn with_checked<T>(
    path: &Path,
    judge: bool,
    work: impl FnOnce(&[CertifiedSource<'_>], &[ProvedClause], &BTreeSet<&str>) -> T,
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
        let proved = if judge {
            let name = path.to_string_lossy();
            let mut module = CheckedModule::from(&resolved);
            module.path = &name;
            proved_of(&[module], &lint::file_clauses(&name, &resolved))
        } else {
            Vec::new()
        };
        return Ok(work(&functions, &proved, &BTreeSet::new()));
    }
    project::with_authenticated_project_reporting(
        path,
        |snapshot| {
            snapshot.check()?;
            let revision = snapshot.retain_revision();
            let dependencies = lint::dependencies(&revision);
            let checked = revision.whole_checked_modules()?;
            let modules = checked.modules();
            let unlisted: BTreeSet<&str> = modules
                .iter()
                .filter(|module| dependencies.contains(module.path))
                .flat_map(|module| &module.functions)
                .map(|function| function.id.as_str())
                .collect();
            let functions = certified_sources(revision.sources(), &modules);
            let proved = if judge {
                proved_of(&modules, &lint::proved_clauses(&revision, true)?)
            } else {
                Vec::new()
            };
            Ok(work(&functions, &proved, &unlisted))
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
