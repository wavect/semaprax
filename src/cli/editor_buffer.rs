//! One-shot in-memory source projections. Stdin is the only source authority.
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

const MAX_SOURCE: u64 = 16 * 1024 * 1024;
const MAX_REPORT: usize = 16 * 1024 * 1024;
const LABEL: &str = "editor.spx";

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let Some(operation) = args.first() else {
        return Err(2);
    };
    let tail = &args[1..];
    let offset = match (operation.as_str(), tail) {
        ("query" | "format-edits" | "check" | "symbols", []) | ("rename", [_, _]) => None,
        ("at", [offset]) if !offset.is_empty() && offset.bytes().all(|b| b.is_ascii_digit()) => {
            Some(offset.parse::<usize>().map_err(|_| 2u8)?)
        }
        _ => {
            eprintln!("invalid editor-buffer operation or arguments");
            return Err(2);
        }
    };
    let limit = if matches!(operation.as_str(), "symbols" | "at" | "rename") {
        1024 * 1024
    } else {
        MAX_SOURCE
    };
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| 1u8)?;
    if bytes.len() as u64 > limit {
        eprintln!("editor-buffer source exceeds its bound");
        return Err(1);
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| {
        eprintln!("editor-buffer source is not UTF-8");
        1u8
    })?;
    let unsupported = || {
        eprintln!("editor-buffer source or request outside checked navigation profile");
        1u8
    };
    let projection = match operation.as_str() {
        "check" => check_projection(source)?,
        "symbols" | "at" => {
            semaprax::editor_sites::symbols(source, offset).ok_or_else(unsupported)?
        }
        "rename" => {
            semaprax::editor_sites::rename(source, &tail[0], &tail[1]).ok_or_else(unsupported)?
        }
        _ => source_projection(source, operation)?,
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

fn source_projection(source: &str, operation: &str) -> Result<serde_json::Value, u8> {
    let (program, comments) =
        semaprax::parse_with_comments(source, Path::new(LABEL)).map_err(|_| {
            eprintln!("editor-buffer source could not be parsed");
            1u8
        })?;
    Ok(if operation == "query" {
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
    })
}

// The ordinary checker also enforces the selected-import boundary. On
// success it returns only the program, so recover its warnings explicitly.
fn check_projection(source: &str) -> Result<serde_json::Value, u8> {
    let diagnostics = match semaprax::check(source, Path::new(LABEL)) {
        Ok(program) => semaprax::verify::verify(&program),
        Err(errors) => errors,
    };
    let refused = || {
        eprintln!("editor-buffer diagnostics cannot be represented");
        1u8
    };
    if diagnostics.len() > 8192 {
        return Err(refused());
    }
    let mut budget = MAX_REPORT;
    let mut rows = Vec::with_capacity(diagnostics.len());
    let mut rejected = false;
    for diagnostic in diagnostics {
        // Bound worst-case JSON escaping before retaining copied messages.
        let cost = diagnostic
            .message
            .len()
            .saturating_mul(6)
            .saturating_add(256);
        budget = budget.checked_sub(cost).ok_or_else(refused)?;
        let span = diagnostic.span.ok_or_else(refused)?;
        if diagnostic.path.as_deref().is_some_and(|p| p != LABEL)
            || source.get(span.start..span.end).is_none()
        {
            return Err(refused());
        }
        rejected |= diagnostic.severity.is_error();
        rows.push(serde_json::json!({
            "code": diagnostic.code, "severity": diagnostic.severity.as_str(),
            "message": diagnostic.message.as_ref(), "start":span.start, "end":span.end,
        }));
    }
    let status = if rejected { "rejected" } else { "valid" };
    Ok(serde_json::json!({"status":status,"diagnostics":rows}))
}
