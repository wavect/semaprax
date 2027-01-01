//! Initial form values. Locked fields also constrain complete HTTP write proposals.
use super::{shape_error, translate::js_string, Entity, Function, Translator, Ty};
use crate::ast::{ExprKind, UnaryOp};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeMap;

pub(super) const HELP: &str = "use a pure zero-argument <entity>_defaults returning a direct <RecordName>Defaults or <RecordName>LockedDefaults literal with one or more matching bool, i64 or single-line string fields; omit references and workflow fields";

fn literal(ty: &Ty, expr: &ExprKind) -> Option<String> {
    match (ty, expr) {
        (Ty::Bool, ExprKind::Bool(value)) => Some(value.to_string()),
        (Ty::Int, ExprKind::Int(value)) => Some(format!("{value}n")),
        (
            Ty::Int,
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            },
        ) => {
            let ExprKind::Int(magnitude) = &value.kind else {
                return None;
            };
            Some(format!("{}n", magnitude.checked_neg()?))
        }
        // Text inputs strip newlines and textareas normalize CRLF. Keep
        // this profile independent of the control chosen for a field.
        (Ty::Str, ExprKind::String(text)) if !text.contains(['\r', '\n']) => Some(js_string(text)),
        _ => None,
    }
}

pub(super) fn project(
    function: &Function,
    owner: &Entity,
    record: &Entity,
    locked: bool,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    let invalid = |reason: &str| {
        vec![shape_error(
            format!("invalid defaults `{}`: {reason}", function.name),
            function.name_span,
            HELP,
        )]
    };
    if !function.params.is_empty() || record.fields.is_empty() {
        return Err(invalid("expected no parameters and at least one default"));
    }
    let mut fields = BTreeMap::new();
    for field in &record.fields {
        if !owner.fields.iter().any(|target| {
            target.name == field.name && target.ty == field.ty && target.reference.is_none()
        }) {
            return Err(invalid("expected an exact non-reference stored field"));
        }
        fields.insert(field.name.as_str(), &field.ty);
    }
    let mut result = Vec::new();
    for field in Translator::constructor(function, "defaults")? {
        let value = fields
            .remove(field.name.as_str())
            .and_then(|ty| literal(ty, &field.value.kind))
            .ok_or_else(|| invalid("expected a supported literal for each default"))?;
        let lock = if locked { ", locked: true" } else { "" };
        result.push(format!(
            "{{ name: {}, value: {value}{lock} }}",
            js_string(&field.name)
        ));
    }
    if !fields.is_empty() {
        return Err(invalid("missing default"));
    }
    Ok(result)
}
