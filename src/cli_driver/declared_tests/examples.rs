//! Bounded adjacent examples for the single-file test route.
//!
//! The original checked source remains authoritative. The additional test
//! functions exist only in the temporary in-memory test program.
use super::{report, source_execution};
use semaprax::ast::{ParamMode, Program, Type};
use semaprax::diagnostic::Diagnostic;
use serde_json::{json, Value};
use std::path::Path;

const PREFIX: &str = "example:";
const MAX_EXAMPLES: usize = 32;

fn literal(text: &str, ty: &Type) -> bool {
    match ty {
        Type::Bool => matches!(text, "true" | "false"),
        Type::I64 => text
            .parse::<i64>()
            .is_ok_and(|value| value.to_string() == text),
        _ => false,
    }
}

/// Produce a checked-source candidate, or refuse a malformed/misplaced marker.
fn expand(
    source: &str,
    program: &Program,
    rows: &mut Vec<Value>,
) -> Result<Option<String>, String> {
    if !source.contains(PREFIX) {
        return Ok(None);
    }
    let (_, comments) = semaprax::lexer::lex_with_comments(source, "examples.spx")
        .map_err(|error| error.to_string())?;
    let mut expanded = source.to_owned();
    let mut count = 0usize;
    let mut previous_end = 0usize;
    let mut previous_function: Option<&str> = None;
    let mut per_function = std::collections::BTreeMap::<&str, usize>::new();
    for comment in comments
        .items
        .iter()
        .filter(|comment| comment.text.trim_start().starts_with(PREFIX))
    {
        if !comment.own_line {
            return Err("example marker must occupy its own line".into());
        }
        count += 1;
        if count > MAX_EXAMPLES {
            return Err("at most 32 adjacent examples are allowed".into());
        }
        let function = program
            .functions
            .iter()
            .filter(|f| f.span.end <= comment.offset)
            .max_by_key(|f| f.span.end)
            .ok_or("example must follow a function")?;
        let start = if previous_function == Some(function.stable_id.as_str()) {
            previous_end
        } else {
            function.span.end
        };
        if source
            .get(start..comment.offset)
            .is_none_or(|gap| !gap.trim().is_empty())
        {
            return Err("example must directly follow its function or another example".into());
        }
        previous_end = source[comment.offset..]
            .find('\n')
            .map_or(source.len(), |n| comment.offset + n + 1);
        previous_function = Some(&function.stable_id);
        if !function.explicit_id
            || function.stable_id.starts_with('-')
            || function.session_follows().is_some()
            || !function
                .stable_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            || !function.effects.is_empty()
            || function.yields.is_some()
            || !function.type_parameters.is_empty()
            || function.is_law()
            || !matches!(function.return_type, Type::I64 | Type::Bool)
            || function
                .params
                .iter()
                .any(|p| p.mode != ParamMode::Value || !matches!(p.ty, Type::I64 | Type::Bool))
        {
            return Err("example requires an explicitly identified pure scalar function".into());
        }
        let body = comment
            .text
            .trim_start()
            .strip_prefix(PREFIX)
            .unwrap()
            .trim();
        let (inputs, expected) = body
            .split_once("=>")
            .ok_or("example needs `(inputs) => result`")?;
        let inputs = inputs
            .trim()
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .ok_or("example inputs need parentheses")?;
        let arguments: Vec<_> = if inputs.trim().is_empty() {
            Vec::new()
        } else {
            inputs.split(',').map(str::trim).collect()
        };
        let expected = expected.trim();
        if arguments.len() != function.params.len()
            || !arguments
                .iter()
                .zip(&function.params)
                .all(|(value, param)| literal(value, &param.ty))
            || !literal(expected, &function.return_type)
        {
            return Err("example arguments or result do not match the scalar signature".into());
        }
        let ordinal = per_function.entry(&function.stable_id).or_default();
        *ordinal += 1;
        let id = format!("{}.example{}", function.stable_id, ordinal);
        if id.len() > semaprax::project::MAX_STABLE_ID_BYTES {
            return Err("example ID exceeds the case selector budget".into());
        }
        rows.push(json!({"id": id, "function": function.stable_id, "inputs": arguments, "expected": expected}));
        // Both the ID and the name are rechecked with the complete original program.
        expanded.push_str(&format!("\n@id(\"{}.example{}\") fn test_semaprax_example_{}() -> i64 {{ if {}({}) == {} {{ 0 }} else {{ 1 }} }}\n", function.stable_id, ordinal, count, function.name, arguments.join(", "), expected));
    }
    Ok((count != 0).then_some(expanded))
}

type CheckedExamples = (Option<Program>, Vec<Value>);

pub(crate) fn checked(
    source: &str,
    program: &Program,
    path: &Path,
) -> Result<CheckedExamples, Vec<Diagnostic>> {
    let mut rows = Vec::new();
    let candidate = expand(source, program, &mut rows).map_err(|message| {
        vec![
            Diagnostic::io("SPX-P131", format!("invalid adjacent example: {message}"))
                .at_path(&program.path),
        ]
    })?;
    let expanded = candidate
        .map(|text| semaprax::check(&text, path))
        .transpose()?;
    Ok((expanded, rows))
}

/// Keep the ordinary semantic graph byte-for-byte intact. The surrounding
/// document binds examples to both stable identities and exact source bytes.
pub(crate) fn graph(path: &Path) -> Result<(), u8> {
    let (program, text) = source_execution::checked_with_text(path, false)?;
    let (_, rows) = checked(&text, &program, path).map_err(|errors| report(&errors, false))?;
    let graph = semaprax::graph::to_json(&program).map_err(|errors| report(&errors, false))?;
    let source = semaprax::audit_capsule::sha256_digest(text.as_bytes());
    println!(
        r#"{{"schema":"semaprax.graph-examples.v1","source":"{source}","examples":{},"graph":{graph}}}"#,
        Value::Array(rows)
    );
    Ok(())
}
