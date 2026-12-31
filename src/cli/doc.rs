//! `semaprax doc <file|project> [--module <path>] [--json]`: documentation,
//! rendered from the checked program and bound to its graph revision.

mod diff;
pub(crate) use diff::diff;
use std::path::PathBuf;

use semaprax::diagnostic::Diagnostic;
use semaprax::doc::lookup::{self, Query, Report};
use semaprax::{doc, verify};

pub(crate) struct DocOptions {
    pub(crate) input: PathBuf,
    pub(crate) json: bool,
    pub(crate) module: Option<String>,
    /// `--contracts`: signatures, contracts and descriptions only.
    contracts: bool,
    query: Option<Query>,
    /// `--max-bytes` without a query selects the budgeted overview.
    overview: bool,
    max_bytes: usize,
}

const USAGE: &str = "doc requires exactly <file|project> [--module <source-path>] [--json]";

pub(crate) fn parse(args: &[String]) -> Result<DocOptions, u8> {
    let mut input = None;
    let mut json = false;
    let mut module = None;
    let mut contracts = false;
    let mut query = None;
    let mut max_bytes = None;
    let mut args = args.iter();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--links" if query.is_none() => query = Some(Query::Links),
            "--id" if query.is_none() => {
                let id = args
                    .next()
                    .filter(|id| !id.is_empty() && !id.starts_with('-'))
                    .ok_or_else(|| {
                        eprintln!("--id requires a persistent identity");
                        2
                    })?;
                query = Some(Query::Identity(id.clone()));
            }
            "--max-bytes" if max_bytes.is_none() => {
                let limit = args
                    .next()
                    .filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
                    .and_then(|value| value.parse::<usize>().ok())
                    .filter(|value| (1..=lookup::MAX_BYTES).contains(value))
                    .ok_or_else(|| {
                        eprintln!(
                            "--max-bytes requires an integer from 1 to {}",
                            lookup::MAX_BYTES
                        );
                        2
                    })?;
                max_bytes = Some(limit);
            }
            "--module" if module.is_none() => {
                module = Some(
                    args.next()
                        .filter(|value| !value.starts_with('-'))
                        .ok_or_else(|| {
                            eprintln!("{USAGE}");
                            2
                        })?
                        .clone(),
                );
            }
            "--contracts" if !contracts => contracts = true,
            "--json" if !json => json = true,
            "--json" => {
                eprintln!("duplicate doc option --json");
                return Err(2);
            }
            option if option.starts_with('-') => {
                eprintln!("unknown doc option `{option}`");
                return Err(2);
            }
            path if input.is_none() => input = Some(PathBuf::from(path)),
            _ => {
                eprintln!("{USAGE}");
                return Err(2);
            }
        }
    }
    let input = input.ok_or_else(|| {
        eprintln!("{USAGE}");
        2
    })?;
    if contracts && (query.is_some() || max_bytes.is_some()) {
        eprintln!("doc --contracts prints the complete contracts view; omit --id, --links and --max-bytes");
        return Err(2);
    }
    let overview = max_bytes.is_some() && query.is_none();
    if overview && json {
        eprintln!("doc --max-bytes prints a text overview; omit --json, or omit --max-bytes for the complete JSON document");
        return Err(2);
    }
    Ok(DocOptions {
        input,
        json,
        module,
        contracts,
        query,
        overview,
        max_bytes: max_bytes.unwrap_or(lookup::DEFAULT_BYTES),
    })
}

fn publish(result: Report) -> Result<(), u8> {
    print!("{}", result.output);
    if result.valid {
        Ok(())
    } else {
        Err(1)
    }
}

/// Check the file, then print its documentation. Diagnostics are reported
/// through `report`, which returns the exit status for a failed run.
pub(crate) fn run(options: DocOptions, report: impl Fn(&[Diagnostic]) -> u8) -> Result<(), u8> {
    let input = super::project::resolve_positional(options.input.clone());
    if super::project::is_project_manifest(&input) {
        if let Some(query) = &options.query {
            let result = semaprax::project::with_authenticated_project(&input, |snapshot| {
                lookup::project(
                    &snapshot.retain_revision(),
                    options.module.as_deref(),
                    query,
                    options.max_bytes,
                )
            })
            .map_err(|diagnostics| report(&diagnostics))?;
            return publish(result);
        }
        let output = semaprax::project::with_authenticated_project(&input, |snapshot| {
            let revision = snapshot.retain_revision();
            let module = options.module.as_deref();
            if options.contracts {
                doc::contracts::project(&revision, module, options.json)
            } else if options.overview {
                doc::overview::project(&revision, module, options.max_bytes)
            } else {
                doc::project::render(&revision, module, options.json)
            }
        })
        .map_err(|diagnostics| report(&diagnostics))?;
        print!("{output}");
        return Ok(());
    }
    if options.module.is_some() {
        eprintln!("--module requires a Project input");
        return Err(2);
    }
    let source = std::fs::read_to_string(&options.input).map_err(|error| {
        report(&[Diagnostic::io(
            "SPX-I001",
            format!("cannot read {}: {error}", options.input.display()),
        )])
    })?;
    if let Some(query) = &options.query {
        let result = lookup::file(
            &options.input.to_string_lossy(),
            &source,
            query,
            options.max_bytes,
        )
        .map_err(|diagnostics| report(&diagnostics))?;
        return publish(result);
    }
    let (program, comments) =
        semaprax::parse_with_comments(&source, &options.input).map_err(|error| report(&[error]))?;
    let diagnostics = verify::verify(&program);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        return Err(report(&diagnostics));
    }
    let output = if options.contracts {
        doc::contracts::file(&doc::document(&program, &comments), options.json)
    } else if options.overview {
        doc::overview::file(
            &options.input.to_string_lossy(),
            doc::document(&program, &comments),
            options.max_bytes,
        )
        .map_err(|diagnostics| report(&diagnostics))?
    } else if options.json {
        doc::json(&program, &comments)
    } else {
        doc::markdown(&program, &comments)
    };
    print!("{output}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn doc_grammar_is_closed() {
        let options = parse(&strings(&["source.spx"])).unwrap();
        assert_eq!(options.input, PathBuf::from("source.spx"));
        assert!(!options.json);
        let options = parse(&strings(&["--json", "source.spx"])).unwrap();
        assert_eq!(options.input, PathBuf::from("source.spx"));
        assert!(options.json);
        assert!(parse(&strings(&["source.spx", "--json"])).unwrap().json);
        assert!(
            parse(&strings(&["source.spx", "--contracts"]))
                .unwrap()
                .contracts
        );
        assert_eq!(
            parse(&strings(&[
                "semaprax.toml",
                "--module",
                "src/core.spx",
                "--json"
            ]))
            .unwrap()
            .module
            .as_deref(),
            Some("src/core.spx")
        );
        for malformed in [
            &["semaprax.toml", "--module"][..],
            &["semaprax.toml", "--module", "--json"][..],
            &[
                "semaprax.toml",
                "--module",
                "src/core.spx",
                "--module",
                "src/app.spx",
            ][..],
            &[][..],
            &["--json"][..],
            &["--unknown", "source.spx"][..],
            &["source.spx", "extra"][..],
            &["source.spx", "--json", "--json"][..],
            &["source.spx", "--contracts", "--contracts"][..],
            &["source.spx", "--contracts", "--links"][..],
            &["source.spx", "--contracts", "--max-bytes", "64"][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }
}
