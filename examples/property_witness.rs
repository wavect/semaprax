//! Read-only, deterministic reduction or exact replay of one property witness.
use semaprax::properties::{reduce_counterexample, DEFAULT_SEED};
use std::io::{Read, Write};
use std::path::Path;

fn number<T: std::str::FromStr>(input: &str) -> Result<T, String> {
    if input.is_empty() || !input.bytes().all(|b| b.is_ascii_digit()) {
        return Err("expected unsigned decimal integer".into());
    }
    input.parse().map_err(|_| "integer out of range".into())
}

fn receipt(path: &Path) -> Result<Vec<u8>, String> {
    const LIMIT: u64 = 65536;
    if !path.is_file() {
        return Err("expected regular receipt file".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| "unreadable receipt")?;
    if bytes.len() as u64 > LIMIT {
        return Err("oversized receipt".into());
    }
    Ok(bytes)
}

fn run(args: &[String]) -> Result<i32, String> {
    let [path, id, options @ ..] = args else {
        return Err("usage: property_witness FILE ID [--seed N] [--max-cases N] [--max-probes N] [--verify FILE]".into());
    };
    let (mut seed, mut cases, mut probes, mut verify) = (None, None, None, None);
    for pair in options.chunks(2) {
        let [flag, value] = pair else {
            return Err("missing option value".into());
        };
        match flag.as_str() {
            "--seed" if seed.is_none() => seed = Some(number(value)?),
            "--max-cases" if cases.is_none() => cases = Some(number(value)?),
            "--max-probes" if probes.is_none() => probes = Some(number(value)?),
            "--verify" if verify.is_none() => verify = Some(receipt(Path::new(value))?),
            _ => return Err("unknown or repeated option".into()),
        }
    }
    let mut bytes = reduce_counterexample(
        Path::new(path),
        id,
        seed.unwrap_or(DEFAULT_SEED),
        cases.unwrap_or(64),
        probes.unwrap_or(256),
    )
    .map_err(|errors| format!("{errors:?}"))?
    .into_bytes();
    bytes.push(b'\n');
    if verify.is_some_and(|expected| expected != bytes) {
        return Ok(1);
    }
    std::io::stdout()
        .lock()
        .write_all(&bytes)
        .map_err(|_| "output failed")?;
    Ok(0)
}

fn main() {
    let args: Result<Vec<_>, _> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string())
        .collect();
    let result = args
        .map_err(|_| String::from("non-UTF-8 argument"))
        .and_then(|args| run(&args));
    std::process::exit(result.unwrap_or_else(|error| {
        eprintln!("{error}");
        2
    }));
}
