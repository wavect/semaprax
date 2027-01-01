use super::{guided, properties, property_number, property_seed, report_all};
use std::path::Path;

fn invalid(message: &str) -> u8 {
    eprintln!("properties --instance: {message}");
    2
}

pub(super) fn run(path: &Path, args: &[String]) -> Result<(), u8> {
    let mut args = args.iter().map(String::as_str);
    let mut requests = Vec::new();
    let mut options = properties::PropertyTestOptions::default();
    let mut strict = false;
    let mut verify = None;
    let mut seen = std::collections::BTreeSet::new();
    while let Some(option) = args.next() {
        if option != "--instance" && !seen.insert(option) {
            return Err(invalid("duplicate option"));
        }
        match option {
            "--instance" => {
                let id = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or_else(|| invalid("expected a template ID"))?;
                let types = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or_else(|| invalid("expected type arguments"))?;
                requests.push((id.to_owned(), types.to_owned()));
            }
            "--strict" => strict = true,
            "--max-cases" => {
                let value = args
                    .next()
                    .ok_or_else(|| invalid("missing max-cases value"))?;
                options.max_cases = property_number(option, value)?;
            }
            "--seed" => {
                let value = args.next().ok_or_else(|| invalid("missing seed value"))?;
                options.seed = property_seed(option, value)?;
            }
            "--verify" => {
                let value = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or_else(|| invalid("missing receipt path"))?;
                verify = Some(Path::new(value));
            }
            _ => return Err(invalid("unknown option")),
        }
    }
    if requests.is_empty() {
        return Err(invalid("expected at least one instance"));
    }
    let previous = verify.map(|p| guided::expected(p, invalid)).transpose()?;
    let output = properties::sample_instances(path, &requests, options.max_cases, options.seed)
        .map_err(|errors| {
            report_all(&errors, false);
            2
        })?;
    if output.len() >= 64 * 1024 || output.contains('\n') {
        return Err(invalid("invalid or oversized report"));
    }
    let value: serde_json::Value =
        serde_json::from_str(&output).map_err(|_| invalid("invalid report"))?;
    let status = value
        .get("status")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| invalid("report has no status"))?;
    if let Some(bytes) = previous {
        if bytes.strip_suffix(b"\n") != Some(output.as_bytes()) {
            eprintln!("properties --instance: receipt mismatch");
            return Err(1);
        }
    }
    println!("{output}");
    if strict && status != "passed" {
        Err(1)
    } else {
        Ok(())
    }
}
