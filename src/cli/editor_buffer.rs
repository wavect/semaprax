//! In-memory source projections. Stdin is the only source authority.
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

const MAX_SOURCE: u64 = 16 * 1024 * 1024;
const MAX_REPORT: usize = 16 * 1024 * 1024;
mod calls;
mod compact_source;
mod complete;
mod create;
mod explain;
mod explain_context;
mod hierarchy;
mod hints;
mod outline;
mod session;
mod suggest;
mod triage;

const LABEL: &str = "editor.spx";

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let Some(operation) = args.first() else {
        return Err(2);
    };
    let tail = &args[1..];
    if operation == "complete" {
        return complete::run(tail);
    }
    if operation == "sketch-session" {
        return session::run(tail);
    }
    if operation == "calls" {
        return calls::run(tail);
    }
    if operation == "hierarchy" {
        return hierarchy::run(tail);
    }
    if operation == "hints" {
        return hints::run(tail);
    }
    let (review, tail) = match (operation.as_str(), tail) {
        ("sketch-review", [_, mode]) => {
            let mode = match mode.as_str() {
                "--brief" => create::Review::Brief,
                "--compact" => create::Review::Compact,
                "--edits" => create::Review::Edits,
                _ => return Err(2),
            };
            (mode, &tail[..1])
        }
        _ => (create::Review::Full, tail),
    };
    let mut budget = MAX_REPORT;
    let offset = match (operation.as_str(), tail) {
        ("sketch" | "sketch-batch" | "sketch-check", []) => None,
        ("query" | "format-edits" | "check" | "symbols" | "outline", []) | ("rename", [_, _]) => {
            None
        }
        (
            "triage"
            | "create"
            | "sketch-review"
            | "suggest"
            | "suggest-markers"
            | "compact-source"
            | "compact-source-reversible"
            | "compact-source-text",
            [limit],
        ) if !limit.is_empty() && limit.bytes().all(|b| b.is_ascii_digit()) => {
            budget = limit.parse::<usize>().map_err(|_| 2u8)?;
            if !(1..=MAX_REPORT).contains(&budget) {
                return Err(2);
            }
            None
        }
        ("preview" | "preview-markers" | "compact-source-replay", [before, after])
            if suggest::digest(before) && suggest::digest(after) =>
        {
            None
        }
        ("explain", [offset, limit])
            if [offset, limit]
                .iter()
                .all(|arg| !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_digit())) =>
        {
            budget = limit.parse::<usize>().map_err(|_| 2u8)?;
            if !(1..=MAX_REPORT).contains(&budget) {
                return Err(2);
            }
            Some(offset.parse::<usize>().map_err(|_| 2u8)?)
        }
        ("at", [offset]) if !offset.is_empty() && offset.bytes().all(|b| b.is_ascii_digit()) => {
            Some(offset.parse::<usize>().map_err(|_| 2u8)?)
        }
        _ => {
            eprintln!("invalid editor-buffer operation or arguments");
            return Err(2);
        }
    };
    let limit = if matches!(
        operation.as_str(),
        "create" | "sketch" | "sketch-batch" | "sketch-check" | "sketch-review"
    ) {
        create::MAX_INPUT
    } else if matches!(
        operation.as_str(),
        "outline"
            | "suggest"
            | "suggest-markers"
            | "preview"
            | "preview-markers"
            | "compact-source"
            | "compact-source-reversible"
            | "compact-source-replay"
            | "compact-source-text"
    ) {
        suggest::MAX_BUFFER as u64
    } else if matches!(operation.as_str(), "symbols" | "at" | "rename") {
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
    if operation == "sketch-review" {
        return create::review(source, budget, review);
    }
    if matches!(
        operation.as_str(),
        "create" | "sketch" | "sketch-batch" | "sketch-check"
    ) {
        let text = if operation == "create" {
            create::canonical(source, budget).ok_or_else(|| {
                eprintln!("editor-buffer create refused draft or output budget");
                1u8
            })?
        } else {
            create::sketches(source, operation).map_err(|member| {
                eprintln!("editor-buffer {operation} refused member {member}");
                1u8
            })?
        };
        let mut stdout = std::io::stdout().lock();
        return stdout
            .write_all(text.as_bytes())
            .and_then(|_| stdout.flush())
            .map_err(|_| 1u8);
    }
    let unsupported = || {
        eprintln!("editor-buffer source or request outside checked navigation profile");
        1u8
    };
    let source_sha256 = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(&bytes))
    );
    let projection = match operation.as_str() {
        "check" => check_projection(source, None)?,
        "suggest-markers" | "preview-markers" => {
            suggest::markers::project(source, &source_sha256, tail)?
        }
        "suggest" | "preview" => suggest::project(source, &source_sha256, tail)?,
        "compact-source"
        | "compact-source-reversible"
        | "compact-source-replay"
        | "compact-source-text" => {
            compact_source::project(source, &source_sha256, operation, tail)?
        }
        "triage" => triage::group(check_projection(source, None)?, budget, &source_sha256)
            .ok_or_else(|| {
                eprintln!("editor-buffer triage cannot fit its first diagnostic or envelope");
                1u8
            })?,
        "explain" => check_projection(source, Some((offset.ok_or(2u8)?, budget, &source_sha256)))?,
        "outline" => outline::project(source).ok_or_else(unsupported)?,
        "symbols" | "at" => {
            semaprax::editor_sites::symbols(source, offset).ok_or_else(unsupported)?
        }
        "rename" => {
            semaprax::editor_sites::rename(source, &tail[0], &tail[1]).ok_or_else(unsupported)?
        }
        _ => source_projection(source, operation)?,
    };
    if operation == "compact-source-text" {
        let text = projection["source"].as_str().ok_or(1u8)?.as_bytes();
        if text.len() > budget {
            eprintln!("editor-buffer report exceeds its bound");
            return Err(1);
        }
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(text)
            .and_then(|_| stdout.flush())
            .map_err(|_| 1u8)?;
        return Ok(());
    }
    let report = envelope(operation, &source_sha256, projection);
    let mut output = serde_json::to_vec(&report).map_err(|_| 1u8)?;
    output.push(b'\n');
    if output.len() > budget {
        eprintln!("editor-buffer report exceeds its bound");
        return Err(1);
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&output)
        .and_then(|_| stdout.flush())
        .map_err(|_| 1u8)
}

#[derive(Clone, Copy)]
pub(crate) enum Inventory {
    Outline,
    Symbols,
}

/// A null projection represents an unsupported source in the multiplexed
/// editor session. The source binding is identical to the one-shot route.
pub(crate) fn session_inventory(source: &str, operation: Inventory) -> serde_json::Value {
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    );
    let (name, projection) = match operation {
        Inventory::Outline => ("outline", outline::project(source)),
        Inventory::Symbols => ("symbols", semaprax::editor_sites::symbols(source, None)),
    };
    envelope(name, &digest, projection.unwrap_or(serde_json::Value::Null))
}

fn envelope(operation: &str, hash: &str, projection: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"schema":"semaprax.editor-buffer.v1","operation":operation,"source_sha256":hash,"projection":projection})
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

// The ordinary checker also enforces the selected-import boundary.
fn checked_diagnostics(
    source: &str,
    include_help: bool,
) -> Result<Vec<semaprax::diagnostic::Diagnostic>, u8> {
    let diagnostics = match semaprax::check_with_diagnostics(source, Path::new(LABEL)) {
        Ok((_, warnings)) => warnings,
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
    for diagnostic in &diagnostics {
        let cost = diagnostic
            .message
            .len()
            .saturating_mul(6)
            .saturating_add(256);
        let help_cost = if include_help {
            diagnostic
                .help
                .as_ref()
                .map_or(0, |h| h.len().saturating_mul(6))
        } else {
            0
        };
        budget = budget
            .checked_sub(cost.saturating_add(help_cost))
            .ok_or_else(refused)?;
        let span = diagnostic.span.ok_or_else(refused)?;
        if diagnostic.path.as_deref().is_some_and(|p| p != LABEL)
            || source.get(span.start..span.end).is_none()
        {
            return Err(refused());
        }
    }
    Ok(diagnostics)
}

fn check_projection(
    source: &str,
    page: Option<(usize, usize, &str)>,
) -> Result<serde_json::Value, u8> {
    let diagnostics = checked_diagnostics(source, page.is_some())?;
    let rejected = diagnostics.iter().any(|d| d.severity.is_error());
    let mut rows = Vec::with_capacity(diagnostics.len());
    for diagnostic in diagnostics {
        let span = diagnostic.span.expect("validated diagnostic span");
        let mut row = serde_json::json!({
            "code": diagnostic.code, "severity": diagnostic.severity.as_str(),
            "message": diagnostic.message.as_ref(), "start":span.start, "end":span.end,
        });
        if page.is_some() {
            row["help"] = serde_json::json!(diagnostic.help);
        }
        rows.push(row);
    }
    let status = if rejected { "rejected" } else { "valid" };
    if let Some((offset, limit, hash)) = page {
        return explain::page(source, rows, status, offset, limit, hash).ok_or_else(|| {
            eprintln!("editor-buffer diagnostics cannot be represented");
            1u8
        });
    }
    Ok(serde_json::json!({"status":status,"diagnostics":rows}))
}
