//! `semaprax fix`: installed and current-source fix planning, and the
//! source-bound application of fixes that `check --json` attaches.

use std::path::{Path, PathBuf};

use super::editor_buffer::attach::{self, Review};
use semaprax::diagnostic::{terminal_field, Diagnostic};
use semaprax::installed_fix_plan::{
    current_source_fix_plan, installed_fix_plan_catalog, FixPlanRequest,
};

pub(crate) enum FixCommand {
    Catalog,
    CurrentSource {
        source: PathBuf,
        automatic_function_id: String,
    },
    Apply {
        source: PathBuf,
        source_sha256: String,
        accepted: Option<Review>,
    },
}

pub(crate) fn parse(args: &[String]) -> Result<FixCommand, u8> {
    match args {
        [option] if option == "--plan" => Ok(FixCommand::Catalog),
        [source, operation, target, option]
            if !source.is_empty()
                && !source.starts_with('-')
                && operation == "assign-function-id"
                && !target.is_empty()
                && !target.starts_with('-')
                && option == "--plan" =>
        {
            Ok(FixCommand::CurrentSource {
                source: PathBuf::from(source),
                automatic_function_id: target.to_owned(),
            })
        }
        [source, option, digest, rest @ ..]
            if !source.is_empty()
                && !source.starts_with('-')
                && option == "--apply"
                && attach::digest(digest) =>
        {
            let accepted = match rest {
                [] => None,
                [flag, kind] if flag == "--accept" => match Review::parse(kind) {
                    Some(kind) => Some(kind),
                    None => return usage(),
                },
                _ => return usage(),
            };
            Ok(FixCommand::Apply {
                source: PathBuf::from(source),
                source_sha256: digest.to_owned(),
                accepted,
            })
        }
        _ => usage(),
    }
}

/// Refuse any bytes other than the ones the caller's diagnostics describe,
/// before deriving edits and again before replacing the file.
fn apply(path: &Path, digest: &str, accepted: Option<Review>) -> Result<String, u8> {
    let read = || {
        let source = std::fs::read_to_string(path).map_err(|error| {
            eprintln!(
                "cannot read {}: {error}",
                terminal_field(&path.to_string_lossy())
            );
            1u8
        })?;
        if attach::sha256(&source) != digest {
            eprintln!("fix refused stale_source; run `semaprax check <file> --json` again");
            return Err(1);
        }
        Ok(source)
    };
    let source = read()?;
    let (candidate, report) = attach::apply_all(&source, path, accepted);
    if candidate != source {
        read()?;
        super::fmt::staged_write::replace_file(path, candidate.as_bytes()).map_err(|error| {
            eprintln!(
                "cannot write {}: {error}",
                terminal_field(&path.to_string_lossy())
            );
            1u8
        })?;
    }
    Ok(format!("{report}\n"))
}

pub(crate) fn run(command: FixCommand, report: impl Fn(&[Diagnostic]) -> u8) -> Result<(), u8> {
    let output = match command {
        FixCommand::Catalog => installed_fix_plan_catalog()
            .map(|catalog| catalog.to_json().to_owned())
            .map_err(|errors| report(&errors))?,
        FixCommand::CurrentSource {
            source,
            automatic_function_id,
        } => {
            let request = FixPlanRequest::assign_function_id(automatic_function_id)
                .map_err(|errors| report(&errors))?;
            current_source_fix_plan(&source, &request)
                .map(|plan| plan.to_json().to_owned())
                .map_err(|errors| report(&errors))?
        }
        FixCommand::Apply {
            source,
            source_sha256,
            accepted,
        } => apply(&source, &source_sha256, accepted)?,
    };
    print!("{output}");
    Ok(())
}

fn usage<T>() -> Result<T, u8> {
    eprintln!(
        "fix requires exactly --plan, <file> assign-function-id <automatic-function-id> --plan or \
         <file> --apply <source-sha256> [--accept <identity|permit>]"
    );
    Err(2)
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn grammar_is_closed() {
        assert!(matches!(
            parse(&strings(&["--plan"])).unwrap(),
            FixCommand::Catalog
        ));
        let FixCommand::CurrentSource {
            source,
            automatic_function_id,
        } = parse(&strings(&[
            "module.spx",
            "assign-function-id",
            "automatic:0",
            "--plan",
        ]))
        .unwrap()
        else {
            panic!("current-source grammar selected the catalog");
        };
        assert_eq!(source, PathBuf::from("module.spx"));
        assert_eq!(automatic_function_id, "automatic:0");

        for malformed in [
            &[][..],
            &["module.spx", "--plan"][..],
            &["--plan", "module.spx"][..],
            &["--unknown"][..],
            &["module.spx", "assign-function-id", "automatic:0"][..],
            &[
                "module.spx",
                "assign-function-id",
                "automatic:0",
                "--unknown",
            ][..],
            &["module.spx", "other", "automatic:0", "--plan"][..],
            &["", "assign-function-id", "automatic:0", "--plan"][..],
            &["--source", "assign-function-id", "automatic:0", "--plan"][..],
            &["module.spx", "assign-function-id", "--target", "--plan"][..],
            &[
                "module.spx",
                "assign-function-id",
                "automatic:0",
                "--plan",
                "extra",
            ][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }
}
