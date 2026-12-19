//! Read-only Project build family decisions. No lowering or toolchain probe.
use super::{cli, project, report_workspace};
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

pub(crate) fn run(args: &[String], private_toolchain: bool) -> Result<(), u8> {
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
