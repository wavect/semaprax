//! `interpret --explain-admission`: a read-only report that runs nothing.
use super::super::{cli, interpreter, property_number, report, Path};
use interpreter::admission_explanation::{explain, explain_project};

const FLAG: &str = "--explain-admission";

/// Every other option but `--json` takes one value, which may look like a flag.
pub(super) fn selected(args: &[String]) -> bool {
    let mut tokens = args.iter().skip(2);
    while let Some(token) = tokens.next() {
        match token.as_str() {
            FLAG => return true,
            "--failure-site" | "--contract-trace" => return false,
            "--json" => {}
            _ => {
                tokens.next();
            }
        }
    }
    false
}

pub(super) fn run(args: &[String], path: &Path) -> Result<(), u8> {
    let invalid = |problem: &str| {
        eprintln!("interpret {FLAG}: {problem}");
        2u8
    };
    let (mut selected, mut json) = (false, false);
    let (mut function, mut revision, mut max_bytes) = (None, None, None);
    let mut flags = args[2..].iter();
    while let Some(flag) = flags.next() {
        match flag.as_str() {
            FLAG if !selected => {
                selected = true;
                continue;
            }
            "--json" if !json => {
                json = true;
                continue;
            }
            _ => {}
        }
        let value = flags
            .next()
            .filter(|value| !value.is_empty() && !value.starts_with('-'))
            .ok_or_else(|| invalid("missing value, or an invalid or repeated option"))?;
        match flag.as_str() {
            "--function" if function.is_none() => function = Some(value.as_str()),
            "--revision" if revision.is_none() => revision = Some(value.as_str()),
            "--max-bytes" if max_bytes.is_none() => {
                max_bytes = Some(property_number(flag, value)?);
            }
            _ => return Err(invalid("invalid or repeated option")),
        }
    }
    let function = function.ok_or_else(|| invalid("requires --function <name|stable-id>"))?;
    let defaults = interpreter::InterpreterOptions::default();
    let options = interpreter::InterpreterOptions::new(
        max_bytes.unwrap_or(defaults.max_bytes),
        defaults.max_steps,
    )
    .map_err(|error| {
        eprintln!("{error}");
        2u8
    })?;
    let input = cli::project::resolve_positional(path.to_path_buf());
    let explained = if cli::project::is_project_manifest(&input) {
        explain_project(&input, function, revision, &options)
    } else {
        explain(&input, function, revision, &options)
    }
    .map_err(|errors| report(&errors, json))?;
    if json {
        println!("{}", explained.report);
    } else {
        print!("{}", explained.text);
    }
    explained.admitted.then_some(()).ok_or(1)
}
