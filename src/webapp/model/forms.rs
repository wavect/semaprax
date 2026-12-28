//! Forms label every stored field. Tables label a subset of stored and computed
//! fields. Neither presentation changes storage, decoding or validation order.
use super::{shape_error, translate::js_string, Entity, Function, Presentation, Translator, Ty};
use crate::ast::ExprKind;
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const HELP: &str = "use a pure zero-argument <entity>_form returning a direct <RecordName>Form literal with one distinct, nonblank string label per stored field in the desired record order";

pub(super) const TABLE_HELP: &str = "use a pure zero-argument <entity>_table returning a direct <RecordName>Table literal with distinct nonblank string labels for one or more stored or computed fields; id and Actions are reserved";

pub(super) fn project(
    function: &Function,
    owner: &Entity,
    record: &Entity,
    role: Presentation,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    let table = role == Presentation::Table;
    let invalid = |reason: &str| {
        vec![shape_error(
            format!("invalid {} `{}`: {reason}", role.label(), function.name),
            function.name_span,
            if table { TABLE_HELP } else { HELP },
        )]
    };
    if !function.params.is_empty() || record.fields.is_empty() {
        return Err(invalid("expected no parameters and at least one label"));
    }
    // A table's declaration supplies its selected keys. Their membership in
    // the owner is checked later against the complete computed inventory.
    let fields = if table { record } else { owner };
    let mut names: BTreeSet<_> = fields
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut labels = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for field in Translator::constructor(function, role.label())? {
        let ExprKind::String(text) = &field.value.kind else {
            return Err(invalid("a label must be a string literal"));
        };
        // Whitespace collapses in the browser's accessible label.
        let mut normalized = String::new();
        for word in text.split_whitespace() {
            if !normalized.is_empty() {
                normalized.push(' ');
            }
            normalized.push_str(word);
        }
        if table
            && (normalized.eq_ignore_ascii_case("id") || normalized.eq_ignore_ascii_case("actions"))
        {
            return Err(invalid("reserved table heading"));
        }
        if normalized.is_empty() || !seen.insert(normalized) {
            return Err(invalid("blank or duplicate label"));
        }
        if !names.remove(field.name.as_str()) {
            return Err(invalid(if table {
                "unknown or repeated column"
            } else {
                "unknown or repeated stored field"
            }));
        }
        labels.insert(field.name.as_str(), text);
    }
    if !names.is_empty() {
        return Err(invalid(if table {
            "a column has no label"
        } else {
            "a stored field has no label"
        }));
    }
    let mut descriptors = Vec::new();
    for field in &record.fields {
        let Some(text) = labels
            .remove(field.name.as_str())
            .filter(|_| field.ty == Ty::Str)
        else {
            return Err(invalid(if table {
                "expected one string field per column"
            } else {
                "expected one string field per stored field"
            }));
        };
        descriptors.push(format!(
            "{{ name: {}, label: {} }}",
            js_string(&field.name),
            js_string(text)
        ));
    }
    if !labels.is_empty() {
        return Err(invalid("unexpected label"));
    }
    Ok(descriptors)
}
