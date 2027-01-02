//! Read-only Project build family decisions. Only `--explain` lowers, in memory;
//! nothing here probes a toolchain.
use super::{cli, project, report, report_workspace};
use semaprax::backend_blockers::{explain_project, Decision, Target, MAX_REPORT_BYTES};
use semaprax::diagnostic::Diagnostic;
use semaprax::project::ProjectProgram;
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;

pub(crate) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| s == "--targets")
}

fn request<'a>(args: &'a [String], targets: &[&str]) -> Option<(PathBuf, Option<&'a str>)> {
    let [_, input, _, tail @ ..] = args else {
        return None;
    };
    if input.is_empty() || input.starts_with('-') {
        return None;
    }
    let focus = match tail {
        [] => None,
        [flag, name] if flag == "--target" && targets.contains(&name.as_str()) => {
            Some(name.as_str())
        }
        _ => return None,
    };
    let path = cli::project::resolve_positional(PathBuf::from(input));
    cli::project::is_project_manifest(&path).then_some((path, focus))
}

const DEFAULT_EXPLANATION_BYTES: usize = 65_536;

struct Request<'a> {
    path: PathBuf,
    target: Target,
    entry: Option<&'a str>,
    max_bytes: usize,
    revision: Option<&'a str>,
}

fn explanation(args: &[String]) -> Option<Request<'_>> {
    let [_, input, _, flag, name, explain, tail @ ..] = args else {
        return None;
    };
    if flag != "--target" || explain != "--explain" || input.is_empty() || input.starts_with('-') {
        return None;
    }
    let target = match name.as_str() {
        "native" => Target::Native,
        "web" | "wasm" => Target::Web,
        _ => return None,
    };
    let (mut entry, mut max_bytes, mut revision) = (None, None, None);
    for pair in tail.chunks(2) {
        let [flag, value] = pair else { return None };
        match flag.as_str() {
            "--entry" if entry.is_none() && !value.is_empty() && !value.starts_with('-') => {
                entry = Some(value.as_str());
            }
            "--revision" if revision.is_none() && !value.is_empty() && !value.starts_with('-') => {
                revision = Some(value.as_str())
            }
            "--max-bytes" if max_bytes.is_none() => {
                let limit = value.parse().ok()?;
                max_bytes = (1..=MAX_REPORT_BYTES).contains(&limit).then_some(limit);
                max_bytes?;
            }
            _ => return None,
        }
    }
    let path = cli::project::resolve_positional(PathBuf::from(input));
    cli::project::is_project_manifest(&path).then_some(Request {
        path,
        target,
        entry,
        revision,
        max_bytes: max_bytes.unwrap_or(DEFAULT_EXPLANATION_BYTES),
    })
}

/// `--explain`: the emitter of the build, without its output or a C compiler.
fn explain(args: &[String]) -> Result<(), u8> {
    let Some(request) = explanation(args) else {
        eprintln!(
            "check requires <project> --targets --target <native|web|wasm> --explain \
             [--entry <stable-id>] [--revision <revision>] [--max-bytes <1..{MAX_REPORT_BYTES}>]"
        );
        return Err(2);
    };
    let path = &request.path;
    let current = |revision: &str| {
        if request
            .revision
            .is_some_and(|expected| expected != revision)
        {
            return Err(vec![Diagnostic::io(
                "SPX-G527",
                "backend explanation revision changed",
            )]);
        }
        Ok(())
    };
    let of = |linked: &ProjectProgram| {
        current(linked.report_revision())?;
        explain_project(linked, request.entry, request.target, request.max_bytes)
    };
    let unjoined = || {
        Diagnostic::io(
            "SPX-G172",
            "this Project does not run as one program, so its emitter is not explained",
        )
        .with_help("law sources, test packages or interfaces select another route; `semaprax build` reports its first refusal")
    };
    let checked = project::explain_authenticated_project(
        path,
        request.entry,
        request.target,
        request.max_bytes,
        request.revision,
        |snapshot| {
            snapshot.check()?;
            if snapshot.manifest().profile().is_some() {
                current(snapshot.project_revision())?;
                return snapshot.explain_profile_build(
                    request.entry,
                    request.target,
                    request.max_bytes,
                );
            }
            let linked = ProjectProgram::join_checked(snapshot, unjoined)?;
            of(&linked)
        },
        |errors| cli::manifest_hint::hint_missing_manifest(errors, path),
    );
    let explained = match checked {
        Ok(explained) => explained,
        // As `check`: a Project that only joins has the revision of the join.
        Err(failure) if failure.reported().is_some_and(ProjectProgram::may_follow) => {
            ProjectProgram::after_refusal(path, failure.into_legacy_unfunded())
                .and_then(|linked| of(&linked))
                .map_err(|errors| report(&errors, true))?
        }
        Err(failure) => return Err(report_workspace(&failure, true)),
    };
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", explained.report)
        .and_then(|()| out.flush())
        .map_err(|_| 1u8)?;
    if explained.decision == Decision::Admitted {
        Ok(())
    } else {
        Err(1)
    }
}

pub(crate) fn run(args: &[String], private_toolchain: bool) -> Result<(), u8> {
    if args.iter().any(|arg| arg == "--explain") {
        return explain(args);
    }
    let targets = cli::build::project_targets(private_toolchain);
    let (path, focus) = request(args, targets).ok_or_else(|| {
        eprintln!(
            "check requires <project> --targets [--target <name>], available: {}",
            targets.join(", ")
        );
        2u8
    })?;
    let (doc, refused) = project::with_authenticated_project_reporting(
        &path,
        |snapshot| {
            snapshot.check()?;
            let manifest = snapshot.manifest();
            let mut rows = serde_json::Map::new();
            let mut refused = false;
            for &target in targets {
                if focus.is_some_and(|name| name != target) {
                    continue;
                }
                let family = project::ProjectManifest::build_target_family(target)
                    .expect("every Project CLI build target has a manifest family");
                let code = match manifest.admit_build_target(target) {
                    Ok(()) => Value::Null,
                    Err(errors) => {
                        refused = true;
                        json!(errors[0].code)
                    }
                };
                rows.insert(target.into(), json!([family, code]));
            }
            Ok((
                json!({
                    "schema":"semaprax.project-targets.v1",
                    "scope":"manifest_only",
                    "revision":snapshot.project_revision(),
                    "matrix":manifest.target_matrix(),
                    "default":cli::build::PROJECT_DEFAULT,
                    "targets":rows,
                }),
                focus.is_some() && refused,
            ))
        },
        |errors| cli::manifest_hint::hint_missing_manifest(errors, &path),
    )
    .map_err(|failure| report_workspace(&failure, true))?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{doc}")
        .and_then(|()| out.flush())
        .map_err(|_| 1u8)?;
    if refused {
        Err(1)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_respects_toolchain_visibility() {
        let args = ["check", "semaprax.toml", "--targets", "--target", "rust"].map(str::to_owned);
        assert!(request(&args, cli::build::project_targets(false)).is_none());
        assert_eq!(
            request(&args, cli::build::project_targets(true)).unwrap().1,
            Some("rust")
        );
        for &target in cli::build::project_targets(true) {
            assert!(project::ProjectManifest::build_target_family(target).is_some());
        }
    }
}
