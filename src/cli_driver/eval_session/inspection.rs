//! Inspection and export share the same checked canonical module.
use super::*;
use semaprax::ast::{ExprKind, Statement};

pub(super) fn replace_once(text: &str, old: &str, new: &str) -> Result<String, Value> {
    let invalid = || refused("edit_mismatch", "expected exactly one nonempty match");
    let start = text.find(old).ok_or_else(invalid)?;
    // rfind catches overlapping matches, e.g. aa appears twice in aaa.
    if old.is_empty() || text.rfind(old) != Some(start) {
        return Err(invalid());
    }
    if text.len() - old.len() + new.len() > SOURCE {
        return Err(refused(
            "source_limit",
            "edited module exceeds the source limit",
        ));
    }
    Ok(text.replacen(old, new, 1))
}

/// Use the file writer, including its read-back checks for short spellings.
pub(super) fn file_text(text: &str) -> Result<String, Value> {
    let source = semaprax::formatted(text, LABEL).map_err(|error| rejected(&[error]))?;
    source_budget(&source)?;
    Ok(source)
}

fn canonical(prepared: &Prepared) -> Result<Prepared, Value> {
    let source = file_text(&prepared.source)?;
    let (program, _, warnings) = check(&source)?;
    Ok(Prepared {
        source,
        program,
        warnings,
        printable: prepared.printable,
        ty: prepared.ty.clone(),
    })
}

fn explain(prepared: &Prepared, answer: &mut Value) -> Result<(), Value> {
    let span = prepared
        .program
        .functions
        .iter()
        .find(|f| f.stable_id == ENTRY_ID)
        .and_then(|entry| match &entry.body.kind {
            ExprKind::Block { statements, .. } => statements.iter().rev().find_map(|s| match s {
                Statement::Let { value, .. } => Some(value.span),
                _ => None,
            }),
            _ => None,
        })
        .ok_or_else(|| refused("type_unavailable", "no expression in checked entry"))?;
    answer["binding"] = json!("definition");
    answer["location"] = json!({"file":LABEL, "line":span.line, "column":span.column});
    answer["dependencies"] = json!(semaprax::project::session_dependencies(
        &prepared.program,
        ENTRY_ID
    ));
    Ok(())
}

pub(super) fn describe_type(prepared: &Prepared) -> Result<Value, Value> {
    let checked = canonical(prepared)?;
    let mut answer = json!({"status":"ok","type":checked.ty,"entry":ENTRY_ID,
        "module":digest(checked.source.as_bytes()),"diagnostics":rows(&checked.warnings)});
    explain(&checked, &mut answer)?;
    Ok(answer)
}

pub(super) fn export_value(prepared: &Prepared) -> Result<Value, Value> {
    let checked = canonical(prepared)?;
    let mut answer = evaluate(&checked)?;
    explain(&checked, &mut answer)?;
    answer["source"] = Value::String(checked.source);
    answer["entry"] = json!(ENTRY_ID);
    Ok(answer)
}
