use super::{properties, property_number, property_seed, report_all};
use std::io::Read;
use std::path::Path;

fn invalid(message: &str) -> u8 {
    eprintln!("properties --guided: {message}");
    2
}

// An existing receipt is only a comparison target. Never deserialize it or
// obtain execution options, source locations or identities from it.
fn expected(path: &Path) -> Result<Vec<u8>, u8> {
    const LIMIT: u64 = 64 * 1024;
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| invalid("cannot inspect receipt"))?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err(invalid("expected a regular receipt file up to 65536 bytes"));
    }
    let file = std::fs::File::open(path).map_err(|_| invalid("cannot open receipt"))?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid("cannot read receipt"))?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid("receipt exceeds 65536 bytes"));
    }
    Ok(bytes)
}

pub(super) fn run(path: &Path, args: &[String]) -> Result<(), u8> {
    let mut args = args.iter().map(String::as_str);
    let id = args
        .next()
        .filter(|id| !id.is_empty() && !id.starts_with('-'))
        .ok_or_else(|| invalid("expected an explicit function ID"))?;
    let mut options = properties::PropertyTestOptions::default();
    let mut probes = properties::MAX_PROBES;
    let mut strict = false;
    let mut brief = false;
    let mut expand = None;
    let mut verify = None;
    let mut seen = std::collections::BTreeSet::new();
    while let Some(option) = args.next() {
        if !seen.insert(option) {
            return Err(invalid("duplicate option"));
        }
        if option == "--brief" {
            brief = true;
            continue;
        }
        if option == "--strict" {
            strict = true;
            continue;
        }
        let value = args.next().ok_or_else(|| invalid("missing option value"))?;
        match option {
            "--max-cases" => options.max_cases = property_number(option, value)?,
            "--max-probes" => probes = property_number(option, value)?,
            "--seed" => options.seed = property_seed(option, value)?,
            "--expand" => {
                let Some(hex) = value.strip_prefix("sha256:") else {
                    return Err(invalid("expected sha256 digest"));
                };
                if hex.len() != 64
                    || !hex
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                {
                    return Err(invalid("expected sha256 digest"));
                }
                expand = Some(value);
            }
            "--verify" => verify = Some(Path::new(value)),
            _ => return Err(invalid("unknown option")),
        }
    }
    if brief && expand.is_some() {
        return Err(invalid("choose --brief or --expand"));
    }
    let previous = verify.map(expected).transpose()?;
    let output = properties::reduce_guided(path, id, options.seed, options.max_cases, probes)
        .map_err(|errors| {
            report_all(&errors, false);
            2
        })?;
    if let Some(bytes) = previous {
        if bytes.strip_suffix(b"\n") != Some(output.as_bytes()) {
            eprintln!("properties --guided: receipt mismatch");
            return Err(1);
        }
    }
    if !brief && expand.is_none() && !strict {
        println!("{output}");
        return Ok(());
    }
    let value: serde_json::Value =
        serde_json::from_str(&output).map_err(|_| invalid("invalid guided report"))?;
    let decision = decision(&value);
    let digest = semaprax::audit_capsule::sha256_digest(format!("{output}\n").as_bytes());
    if expand.is_some_and(|expected| expected != digest) {
        eprintln!("properties --guided: evidence mismatch");
        return Err(1);
    }
    if brief {
        println!("{}", summary(&value, decision, digest));
    } else {
        println!("{output}");
    }
    if strict && decision != 0 {
        Err(decision)
    } else {
        Ok(())
    }
}

fn decision(value: &serde_json::Value) -> u8 {
    if value["observation"]["outcome"] == "counterexample" {
        3
    } else if value["complete"] != true
        || value["runtime"] != 0
        || value["passed"] == 0
        || value["ensures"] == 0
    {
        4
    } else {
        0
    }
}

fn summary(value: &serde_json::Value, decision: u8, digest: String) -> serde_json::Value {
    let obs = &value["observation"];
    let reason = if decision == 3 {
        "counterexample"
    } else if obs["outcome"] == "empty_domain" {
        "empty_domain"
    } else if obs["outcome"] == "deferred" {
        "deferred"
    } else if value["runtime"] != 0 {
        "runtime_failure"
    } else if value["ensures"] == 0 {
        "no_postconditions"
    } else if value["complete"] != true {
        "sampled"
    } else if value["passed"] == 0 {
        "all_filtered"
    } else {
        "complete"
    };
    let mut out = serde_json::json!({"schema":"semaprax.property-brief.v1",
        "id":value["stable_id"],"outcome":reason,"attempted":value["attempted"],
        "passed":value["passed"],"filtered":value["filtered"],"runtime":value["runtime"],"evidence":digest});
    if decision == 3 {
        out["clause"] = obs["ensures_index"].clone();
        out["witness"] = obs["reduced"].clone();
    }
    if reason == "deferred" {
        out["reason"] = obs["reason"].clone();
    }
    if reason == "runtime_failure" {
        out["reason"] = value["first_runtime"]["reason"].clone();
    }
    out
}
