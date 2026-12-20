//! Read-only, source-bound preview for one missing final block brace.
//!
//! `cargo run --example brace_preview -- input.spx` writes one JSON line.
//! `cargo run --example brace_preview -- input.spx --verify report.json`
//! compares that file with a freshly derived report. No input is changed.
use semaprax::diagnostic::Severity;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::path::Path;

const SCHEMA: &str = "semaprax.brace-preview.v1";
const MAX_SOURCE: usize = 4 * 1024 * 1024;
const MAX_RECEIPT: usize = 65536;

fn digest(bytes: &[u8]) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(bytes))
    )
}

fn preview(source: &str) -> Value {
    let source_hash = digest(source.as_bytes());
    let unavailable = || json!({"schema":SCHEMA,"status":"unavailable","source_sha256":source_hash,"authority":false});
    let errors = match semaprax::check(source, Path::new("source.spx")) {
        Ok(_) => return unavailable(),
        Err(errors) => errors,
    };
    let [error] = errors.as_slice() else {
        return unavailable();
    };
    let Some(span) = error.span else {
        return unavailable();
    };
    if error.severity != Severity::Error
        || error.code != "SPX-P106"
        || error.message.as_ref() != "expected `}` after block"
        || span.start != source.len()
        || span.end != source.len()
    {
        return unavailable();
    }
    let mut candidate = String::with_capacity(source.len() + 1);
    candidate.push_str(source);
    candidate.push('}');
    if semaprax::check(&candidate, Path::new("source.spx")).is_err() {
        return unavailable();
    }
    json!({"schema":SCHEMA,"status":"available","authority":false,
        "source_sha256":source_hash,"candidate_sha256":digest(candidate.as_bytes()),
        "diagnostic":{"code":error.code,"start":span.start,"end":span.end},
        "edit":{"start":source.len(),"end":source.len(),"text":"}"}})
}

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, &'static str> {
    if !path.is_file() {
        return Err("regular_file_required");
    }
    let file = std::fs::File::open(path).map_err(|_| "input_unreadable")?;
    let mut bytes = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "input_unreadable")?;
    if bytes.len() > limit {
        return Err("input_limit");
    }
    Ok(bytes)
}

fn render(source: &[u8]) -> Result<Vec<u8>, &'static str> {
    if source.len() > MAX_SOURCE {
        return Err("input_limit");
    }
    let text = std::str::from_utf8(source).map_err(|_| "source_not_utf8")?;
    let mut bytes = serde_json::to_vec(&preview(text)).map_err(|_| "encoding")?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn run(args: &[String]) -> Result<u8, &'static str> {
    let (source, verify) = match args {
        [source] => (source, None),
        [source, flag, receipt] if flag == "--verify" => (source, Some(receipt)),
        _ => return Err("usage: brace_preview <file.spx> [--verify <report.json>]"),
    };
    let path = Path::new(source);
    let original = read_bounded(path, MAX_SOURCE)?;
    let report = render(&original)?;
    if read_bounded(path, MAX_SOURCE)? != original {
        return Err("source_drift");
    }
    if let Some(receipt) = verify {
        if read_bounded(Path::new(receipt), MAX_RECEIPT)? != report {
            return Ok(1);
        }
        // Detect persistent source drift during receipt comparison. This is
        // not an atomic snapshot and cannot detect transient changes.
        if read_bounded(path, MAX_SOURCE)? != original {
            return Err("source_drift");
        }
    }
    io::stdout()
        .lock()
        .write_all(&report)
        .map_err(|_| "output_failed")?;
    Ok(0)
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let status = match run(&args) {
        Ok(status) => status,
        Err(reason) => {
            eprintln!("{reason}");
            2
        }
    };
    std::process::exit(i32::from(status));
}

#[cfg(test)]
#[path = "../tests/support/temp_dir.rs"]
mod temp_dir;

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str = "module demo;\n@id(\"app.main\")\nfn main() -> i64 { ";

    #[test]
    fn offers_only_a_checked_eof_insertion_with_exact_byte_digests() {
        let source = format!("{PREFIX}42");
        let output = preview(&source);
        assert_eq!(output["status"], "available");
        assert_eq!(output["authority"], false);
        assert_eq!(
            output["edit"],
            json!({"start":source.len(),"end":source.len(),"text":"}"})
        );
        assert_eq!(output["source_sha256"], digest(source.as_bytes()));
        assert_eq!(
            output["candidate_sha256"],
            digest(format!("{source}}}").as_bytes())
        );
        assert_eq!(
            render(source.as_bytes()).unwrap(),
            render(source.as_bytes()).unwrap()
        );
        let unicode = format!("// π 👋\n{PREFIX}42\n");
        let unicode_output = preview(&unicode);
        assert_eq!(unicode_output["status"], "available");
        assert_eq!(unicode_output["edit"]["start"], unicode.len());
        assert_ne!(unicode.len(), unicode.chars().count());
    }

    #[test]
    fn refuses_ambiguous_already_valid_or_still_invalid_candidates() {
        for source in [
            format!("{PREFIX}42}}"),
            format!("{PREFIX}42;"),
            format!("{PREFIX}{{ 42"),
            format!("{PREFIX}true"),
            format!("{PREFIX}42 // swallowed at EOF"),
            format!("{PREFIX}42\n@id(\"other\") fn other() -> i64 {{ 1 }}"),
            format!("{PREFIX}\"unterminated"),
        ] {
            assert_eq!(preview(&source)["status"], "unavailable", "{source:?}");
        }
        assert_eq!(render(&[0xff]).unwrap_err(), "source_not_utf8");
        assert_eq!(
            render(&vec![b'x'; MAX_SOURCE + 1]).unwrap_err(),
            "input_limit"
        );
    }

    #[test]
    fn exact_replay_never_edits_crlf_source() {
        let root = temp_dir::TempDir::new("brace-preview");
        let file = root.join("input.spx");
        let receipt = root.join("receipt.json");
        let source = format!("// π 😀\n{PREFIX}42").replace('\n', "\r\n");
        let args = [
            file.to_str().unwrap().to_owned(),
            "--verify".into(),
            receipt.to_str().unwrap().to_owned(),
        ];
        let bytes = render(source.as_bytes()).unwrap();
        assert_eq!(preview(&source)["status"], "available");
        std::fs::write(&file, &source).unwrap();
        std::fs::write(&receipt, &bytes).unwrap();
        assert_eq!(run(&args), Ok(0));
        assert_eq!(std::fs::read(&file).unwrap(), source.as_bytes());
        for malformed in [b"{".to_vec(), [&bytes[..], b" "].concat()] {
            std::fs::write(&receipt, malformed).unwrap();
            assert_eq!(run(&args), Ok(1));
        }
        std::fs::write(&receipt, vec![0; MAX_RECEIPT + 1]).unwrap();
        assert_eq!(run(&args), Err("input_limit"));
        std::fs::write(&receipt, &bytes).unwrap();
        let changed = source.replace("42", "43");
        std::fs::write(&file, &changed).unwrap();
        assert_eq!(run(&args), Ok(1));
        assert_eq!(std::fs::read(&file).unwrap(), changed.as_bytes());
    }

    #[test]
    fn snapshot_hash_changes_for_same_length_drift() {
        let first = format!("{PREFIX}42");
        let second = format!("{PREFIX}43");
        assert_ne!(
            render(first.as_bytes()).unwrap(),
            render(second.as_bytes()).unwrap()
        );
    }
}
