//! One-shot in-memory source projections. Stdin is the only source authority.
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

const MAX_SOURCE: u64 = 16 * 1024 * 1024;
const MAX_REPORT: usize = 16 * 1024 * 1024;
const LABEL: &str = "editor.spx";

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let [operation] = args else {
        eprintln!("editor-buffer requires query or format-edits");
        return Err(2);
    };
    if !matches!(operation.as_str(), "query" | "format-edits") {
        eprintln!("editor-buffer requires query or format-edits");
        return Err(2);
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX_SOURCE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| 1u8)?;
    if bytes.len() as u64 > MAX_SOURCE {
        eprintln!("editor-buffer source exceeds its bound");
        return Err(1);
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| {
        eprintln!("editor-buffer source is not UTF-8");
        1u8
    })?;
    let (program, comments) =
        semaprax::parse_with_comments(source, Path::new(LABEL)).map_err(|_| {
            eprintln!("editor-buffer source could not be parsed");
            1u8
        })?;
    let projection = if operation == "query" {
        let diagnostics = semaprax::verify::verify(&program);
        if diagnostics.iter().any(|d| d.severity.is_error()) {
            eprintln!("editor-buffer source did not verify");
            return Err(1);
        }
        let result =
            semaprax::query::run(&program, &comments, &Default::default()).map_err(|_| 1u8)?;
        serde_json::from_str::<serde_json::Value>(&semaprax::query::json(&result))
            .map_err(|_| 1u8)?
    } else {
        let canonical = semaprax::format::comments::canonical_with_comments(&program, &comments);
        super::fmt::editor_preview(source, &canonical)
    };
    let source_sha256 = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(&bytes))
    );
    let report = serde_json::json!({"schema":"semaprax.editor-buffer.v1","operation":operation,
        "source_sha256":source_sha256,"projection":projection});
    let mut output = serde_json::to_vec(&report).map_err(|_| 1u8)?;
    output.push(b'\n');
    if output.len() > MAX_REPORT {
        eprintln!("editor-buffer report exceeds its bound");
        return Err(1);
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&output)
        .and_then(|_| stdout.flush())
        .map_err(|_| 1u8)
}
