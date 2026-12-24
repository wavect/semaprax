//! `check <project> --contract-verdict`: compose check, tests, property
//! samples and `lock --verify` without writing anything.
use super::{cli, lint, project, report_workspace};
use std::io::Write;
use std::path::PathBuf;

pub(crate) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| s == "--contract-verdict")
}

fn request(args: &[String]) -> Option<(PathBuf, bool)> {
    let (input, json) = match args {
        [_, input, _] => (input, false),
        [_, input, _, flag] if flag == "--json" => (input, true),
        _ => return None,
    };
    if input.is_empty() || input.starts_with('-') {
        return None;
    }
    let path = cli::project::resolve_positional(PathBuf::from(input));
    cli::project::is_project_manifest(&path).then_some((path, json))
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let (path, json) = request(args).ok_or_else(|| {
        eprintln!("check requires <project> --contract-verdict [--json]");
        2u8
    })?;
    let verdict = project::with_authenticated_project_reporting(
        &path,
        |snapshot| {
            let lock = cli::project_lock::status(snapshot);
            snapshot.check()?;
            let revision = snapshot.retain_revision();
            let decided = lint::proved_clauses(&revision)?;
            revision.contract_verdict(lock, &decided)
        },
        |errors| cli::manifest_hint::hint_missing_manifest(errors, &path),
    )
    .map_err(|failure| report_workspace(&failure, json))?;
    let mut out = std::io::stdout().lock();
    if json {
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
