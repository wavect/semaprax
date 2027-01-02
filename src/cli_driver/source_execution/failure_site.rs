//! Opt-in interpreter detail. A receipt is compared as bytes, never executed.
use super::{interpret_options, interpreter, property_number, report, Path};
use std::io::Read;

#[path = "explain_admission.rs"]
mod explain_admission;

/// The result of an opt-in `interpret` report, if `args` select one.
pub(super) fn route(args: &[String], path: &Path) -> Option<Result<(), u8>> {
    if args[0] != "interpret" {
        return None;
    }
    if explain_admission::selected(args) {
        return Some(explain_admission::run(args, path));
    }
    selected(args).then(|| run(args, path))
}

// Every preceding option takes one value. A flag-shaped argument must remain
// an argument. An earlier --contract-trace selects its own exclusive route.
fn selected(args: &[String]) -> bool {
    for token in args.iter().skip(2).step_by(2) {
        match token.as_str() {
            "--failure-site" => return true,
            "--contract-trace" => return false,
            _ => {}
        }
    }
    false
}

fn read_receipt(path: &Path, max_bytes: usize) -> Result<Vec<u8>, u8> {
    let invalid = |_| {
        eprintln!("interpret --failure-site: cannot read receipt");
        1u8
    };
    let metadata = std::fs::symlink_metadata(path).map_err(invalid)?;
    if !metadata.is_file() || metadata.len() > max_bytes as u64 {
        eprintln!("interpret --failure-site: expected a bounded regular receipt file");
        return Err(1);
    }
    let mut bytes = vec![];
    std::fs::File::open(path)
        .map_err(invalid)?
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() > max_bytes {
        eprintln!("interpret --failure-site: oversized receipt");
        return Err(1);
    }
    Ok(bytes)
}

fn run(args: &[String], path: &Path) -> Result<(), u8> {
    let mut filtered = args[..2].to_vec();
    let mut flags = args[2..].iter();
    let mut selected = false;
    let mut fuel = None;
    let mut receipt = None;
    while let Some(flag) = flags.next() {
        if flag == "--failure-site" && !selected {
            selected = true;
            continue;
        }
        let Some(value) = flags.next() else {
            eprintln!("interpret --failure-site: missing value or repeated flag");
            return Err(2);
        };
        match flag.as_str() {
            "--max-steps" if fuel.is_none() => fuel = Some(property_number(flag, value)?),
            "--verify" if receipt.is_none() && !value.is_empty() && !value.starts_with('-') => {
                receipt = Some(Path::new(value));
            }
            "--function" | "--arg" | "--max-bytes" => {
                filtered.push(flag.clone());
                filtered.push(value.clone());
            }
            _ => {
                eprintln!("interpret --failure-site: invalid or repeated option");
                return Err(2);
            }
        }
    }
    let (function, arguments, options) = interpret_options(&filtered)?;
    let options =
        interpreter::InterpreterOptions::new(options.max_bytes, fuel.unwrap_or(options.max_steps))
            .map_err(|error| {
                eprintln!("{error}");
                2
            })?;
    let expected = receipt
        .map(|path| read_receipt(path, options.max_bytes))
        .transpose()?;
    let result = interpreter::failure_site::run(path, &function, &arguments, &options)
        .map_err(|errors| report(&errors, false))?;
    if let Some(bytes) = expected {
        if bytes.strip_suffix(b"\n") != Some(result.envelope.as_bytes()) {
            eprintln!("interpret --failure-site: receipt mismatch");
            return Err(1);
        }
    }
    println!("{}", result.envelope);
    if result.returned {
        Ok(())
    } else {
        Err(1)
    }
}
