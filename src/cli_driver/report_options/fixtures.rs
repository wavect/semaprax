use super::properties;
use std::io::Read;
use std::path::Path;

fn invalid(message: &str) -> u8 {
    eprintln!("properties --fixtures: {message}");
    2
}

fn read(path: &str, limit: u64) -> Result<Vec<u8>, u8> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| invalid("cannot inspect input"))?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(invalid("expected a bounded regular file"));
    }
    let file = std::fs::File::open(path).map_err(|_| invalid("cannot open input"))?;
    let mut buffer = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut buffer)
        .map_err(|_| invalid("cannot read input"))?;
    if buffer.len() as u64 > limit {
        return Err(invalid("input exceeds its byte limit"));
    }
    Ok(buffer)
}

pub(super) fn run(path: &Path, args: &[String]) -> Result<(), u8> {
    let mut args = args.iter().map(String::as_str);
    let request = args
        .next()
        .filter(|s| !s.is_empty() && !s.starts_with('-'))
        .ok_or_else(|| invalid("expected a request file"))?;
    let mut strict = false;
    let mut previous = None;
    while let Some(flag) = args.next() {
        match flag {
            "--strict" if !strict => strict = true,
            "--verify" if previous.is_none() => {
                let name = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or_else(|| invalid("expected a report file"))?;
                previous = Some(read(name, 1024 * 1024)?);
            }
            _ => return Err(invalid("unknown or repeated option")),
        }
    }
    let input = read(request, 64 * 1024)?;
    let request = std::str::from_utf8(&input).map_err(|_| invalid("request must be UTF-8"))?;
    let output =
        properties::fixtures::sample_file(path, request).map_err(|message| invalid(&message))?;
    if previous.is_some_and(|bytes| bytes != output.as_bytes()) {
        eprintln!("properties --fixtures: receipt mismatch");
        return Err(1);
    }
    let value: serde_json::Value =
        serde_json::from_str(&output).map_err(|_| invalid("invalid report"))?;
    print!("{output}");
    if strict && value["status"] != "passed" {
        return Err(1);
    }
    Ok(())
}
