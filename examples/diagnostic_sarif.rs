//! Opt-in, single-source SARIF projection over one checked UTF-8 snapshot.
//!
//! `cargo run --example diagnostic_sarif -- <file.spx>` emits one SARIF 2.1.0
//! document. Exit 0 means verified, 1 means diagnostics include an error and
//! 2 means the snapshot or report could not be represented.
use semaprax::diagnostic::{positions::PositionIndex, Diagnostic};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

const MAX_SOURCE: u64 = 16 * 1024 * 1024;
const MAX_REPORT: usize = 16 * 1024 * 1024;

// Preserve ordinary project-relative separators for editor navigation. An
// absolute path, parent traversal or platform-specific separator is reduced
// to its final component before percent encoding.
fn artifact_uri(path: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let unsafe_path = path.starts_with('/')
        || path.contains('\\')
        || path.contains(':')
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    let label = if unsafe_path {
        path.rsplit(['/', '\\'])
            .find(|part| !part.is_empty() && *part != "." && *part != "..")
            .unwrap_or("source.spx")
    } else {
        path
    };
    let mut result = String::new();
    for &byte in label.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'~' | b'.' | b'/') {
            result.push(char::from(byte));
        } else {
            result.push('%');
            result.push(char::from(HEX[usize::from(byte >> 4)]));
            result.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    result
}

fn analyze(path: &str, source: &str) -> Vec<Diagnostic> {
    match semaprax::check(source, Path::new(path)) {
        Ok(program) => semaprax::verify::verify(&program),
        Err(errors) => errors,
    }
}

fn render(path: &str, source: &str, diagnostics: &[Diagnostic]) -> Result<Vec<u8>, &'static str> {
    if path.is_empty()
        || path.len() > 4096
        || source.len() as u64 > MAX_SOURCE
        || diagnostics.len() > 8192
    {
        return Err("invalid snapshot");
    }
    let uri = artifact_uri(path);
    let digest = format!(
        "{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    );
    let index = PositionIndex::new(path, source);
    // Bound a conservative escaped-size estimate before accumulating rows.
    let mut estimated = 4096usize + uri.len() * 2;
    for diagnostic in diagnostics {
        let fields = diagnostic.message.len() + diagnostic.help.as_deref().map_or(0, str::len);
        estimated = estimated
            .checked_add(fields.saturating_mul(6) + uri.len() + 512)
            .ok_or("report too large")?;
        if estimated > MAX_REPORT {
            return Err("report too large");
        }
    }
    let mut results = Vec::new();
    for diagnostic in diagnostics {
        if diagnostic.path.as_deref().is_some_and(|p| p != path) {
            return Err("diagnostic references another source");
        }
        let mut result = json!({
            "ruleId":diagnostic.code,
            "level":diagnostic.severity.as_str(),
            "message":{"text":diagnostic.message.as_ref()}
        });
        if let Some(help) = &diagnostic.help {
            result["properties"] = json!({"help":help});
        }
        if let Some(span) = diagnostic.span {
            if span.start > span.end {
                return Err("invalid span");
            }
            let start = index.byte_to_position(span.start).ok_or("invalid span")?;
            let end = index.byte_to_position(span.end).ok_or("invalid span")?;
            result["locations"] = json!([{"physicalLocation":{
                "artifactLocation":{"uri":uri,"index":0},
                "region":{"startLine":start.line+1,"startColumn":start.character+1,
                          "endLine":end.line+1,"endColumn":end.character+1}
            }}]);
        }
        results.push(result);
    }
    let report: Value = json!({
        "$schema":"https://json.schemastore.org/sarif-2.1.0.json",
        "version":"2.1.0",
        "runs":[{"tool":{"driver":{"name":"semaprax","version":env!("CARGO_PKG_VERSION")}},
            "columnKind":"utf16CodeUnits",
            "artifacts":[{"location":{"uri":uri},"hashes":{"sha-256":digest}}],
            "results":results}]
    });
    let mut bytes = serde_json::to_vec(&report).map_err(|_| "report encoding")?;
    bytes.push(b'\n');
    if bytes.len() > MAX_REPORT {
        return Err("report too large");
    }
    Ok(bytes)
}

fn run() -> Result<bool, String> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("expected one source path")?;
    if args.next().is_some() {
        return Err("expected one source path".into());
    }
    let label = path.to_str().ok_or("source path is not UTF-8")?;
    let file = std::fs::File::open(&path).map_err(|_| "source cannot be read")?;
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "source cannot be read")?;
    if bytes.len() as u64 > MAX_SOURCE {
        return Err("source exceeds bound".into());
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| "source is not UTF-8")?;
    let diagnostics = analyze(label, source);
    let failed = diagnostics.iter().any(|d| d.severity.is_error());
    let output = render(label, source, &diagnostics).map_err(str::to_owned)?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&output)
        .and_then(|_| stdout.flush())
        .map_err(|_| "output failed")?;
    Ok(failed)
}

fn main() {
    match run() {
        Ok(false) => (),
        Ok(true) => std::process::exit(1),
        Err(error) => {
            eprintln!("SARIF projection failed: {error}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use semaprax::ast::Span;

    fn doc(path: &str, text: &str, diagnostics: &[Diagnostic]) -> Value {
        serde_json::from_slice(&render(path, text, diagnostics).unwrap()).unwrap()
    }

    #[test]
    fn checked_success_and_failure_keep_original_diagnostics() {
        let ok = "module demo;\n@id(\"app.main\")\nfn main() -> i64 { 42 }\n";
        let clean = analyze("a.spx", ok);
        assert!(!clean.iter().any(|d| d.severity.is_error()));
        assert_eq!(
            doc("a.spx", ok, &clean)["runs"][0]["results"]
                .as_array()
                .unwrap()
                .len(),
            clean.len()
        );
        let bad = "module demo;\n@id(\"app.main\")\nfn main() -> i64 { missing }\n";
        let errors = analyze("a.spx", bad);
        assert!(errors.iter().any(|d| d.severity.is_error()));
        let result = doc("a.spx", bad, &errors);
        assert_eq!(result["runs"][0]["results"][0]["ruleId"], errors[0].code);
        assert_eq!(
            result["runs"][0]["results"].as_array().unwrap().len(),
            errors.len()
        );
    }

    #[test]
    fn utf16_crlf_occurrences_and_help_are_preserved() {
        let text = "😀x\r\ny";
        let d = Diagnostic::error(
            "SPX-X",
            "problem",
            Span {
                start: 4,
                end: 5,
                line: 1,
                column: 2,
            },
        )
        .at_path("a.spx")
        .with_help("description only");
        let result = doc("a.spx", text, &[d.clone(), d]);
        assert_eq!(result["runs"][0]["columnKind"], "utf16CodeUnits");
        let rows = result["runs"][0]["results"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0]["locations"][0]["physicalLocation"]["region"],
            json!({"startLine":1,"startColumn":3,"endLine":1,"endColumn":4})
        );
        assert_eq!(rows[0]["properties"]["help"], "description only");
        assert!(rows[0].get("fixes").is_none());
        let end = Diagnostic::error(
            "SPX-Y",
            "later",
            Span {
                start: 7,
                end: 8,
                line: 2,
                column: 1,
            },
        );
        assert_eq!(
            doc("a.spx", text, &[end])["runs"][0]["results"][0]["locations"][0]["physicalLocation"]
                ["region"]["startLine"],
            2
        );
    }

    #[test]
    fn invalid_spans_and_other_sources_refuse() {
        let text = "😀\r\nx";
        for (start, end) in [(1, 4), (0, 1), (5, 6), (9, 9), (4, 0)] {
            let d = Diagnostic::error(
                "SPX-X",
                "bad",
                Span {
                    start,
                    end,
                    line: 1,
                    column: 1,
                },
            );
            assert!(render("a.spx", text, &[d]).is_err());
        }
        let d = Diagnostic::io("SPX-I001", "missing").at_path("other.spx");
        assert!(render("a.spx", text, &[d]).is_err());
    }

    #[test]
    fn uri_hash_and_missing_span_are_explicit() {
        let path = "../a #:%😀.spx";
        let d = Diagnostic::io("SPX-I001", "no location");
        let result = doc(path, "abc", &[d]);
        assert_eq!(
            result["runs"][0]["artifacts"][0]["location"]["uri"],
            "a%20%23%3A%25%F0%9F%98%80.spx"
        );
        assert_eq!(artifact_uri("src/lib.spx"), "src/lib.spx");
        assert_eq!(artifact_uri("/secret/work/lib.spx"), "lib.spx");
        assert_eq!(
            result["runs"][0]["artifacts"][0]["hashes"]["sha-256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(result["runs"][0]["results"][0].get("locations").is_none());
    }
}
