//! Bounded compiler-owned source body locations for contract-fault trials.
use semaprax::digest_hex::LowerHex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

const MAX_SOURCE: u64 = 1024 * 1024;
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

fn read(path: &Path) -> Result<Vec<u8>, ()> {
    if !path.is_file() {
        return Err(());
    }
    let file = File::open(path).map_err(|_| ())?;
    if !file.metadata().map_err(|_| ())?.is_file() {
        return Err(());
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_SOURCE {
        return Err(());
    }
    Ok(bytes)
}

fn render(source: &str, path: &Path, project: Option<&Value>) -> Result<Vec<u8>, ()> {
    if source.is_empty() || source.len() as u64 > MAX_SOURCE {
        return Err(());
    }
    let program = semaprax::check(source, path).map_err(|_| ())?;
    let mut targets = Vec::new();
    for function in &program.functions {
        if !function.explicit_id || semaprax::ast::quantifiers::is_minted(function) {
            continue;
        }
        let span = function.body.span;
        let body = source.as_bytes().get(span.start..span.end).ok_or(())?;
        // Never publish a span that is not exactly an authored braced body.
        if body.first() != Some(&b'{') || body.last() != Some(&b'}') {
            return Err(());
        }
        targets.push((function.stable_id.as_str(), span.start, span.end));
    }
    targets.sort_unstable_by(|a, b| a.0.cmp(b.0));
    if targets.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(());
    }
    let rows: Vec<_> = targets
        .into_iter()
        .map(|(id, start, end)| json!({"id": id, "start": start, "end": end}))
        .collect();
    let mut report = json!({
        "schema": "semaprax.fault-targets.v1",
        "authority": "none",
        "source": format!("sha256:{:x}", LowerHex(Sha256::digest(source.as_bytes()))),
        "revision": semaprax::graph::revision(&program),
        "targets": rows,
    });
    if let Some(binding) = project {
        report["project"] = binding.clone();
    }
    let mut output = serde_json::to_vec(&report).map_err(|_| ())?;
    output.push(b'\n');
    if output.len() > MAX_OUTPUT {
        return Err(());
    }
    Ok(output)
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let operation = || -> Result<Vec<u8>, ()> {
        let [input] = args else {
            return Err(());
        };
        if input.is_empty() || input.starts_with('-') {
            return Err(());
        }
        let path = Path::new(input);
        if path.file_name().is_some_and(|name| name == "semaprax.toml") {
            semaprax::project::with_locked_contract_source(path, |source, project| {
                render(source, Path::new("snapshot.spx"), Some(project))
            })
            .map_err(|_| ())?
        } else {
            let bytes = read(path)?;
            let source = std::str::from_utf8(&bytes).map_err(|_| ())?;
            let output = render(source, path, None)?;
            if read(path)? != bytes {
                return Err(());
            }
            Ok(output)
        }
    };
    let output = operation().map_err(|_| {
        eprintln!("verify --fault-targets: invalid, changed, or unsupported input");
        2
    })?;
    io::stdout().write_all(&output).map_err(|_| 2)
}
