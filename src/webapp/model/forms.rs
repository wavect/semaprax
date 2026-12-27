//! Form metadata is a total permutation of stored fields. Keep it separate
//! from the storage schema, which also owns decoding and validation order.
use super::{shape_error, translate::js_string, Entity, Function, Translator, Ty};
use crate::ast::ExprKind;
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const HELP: &str = "use a pure zero-argument <entity>_form returning a direct <RecordName>Form literal with one distinct, nonblank string label per stored field in the desired record order";

pub(super) fn project(
    function: &Function,
    owner: &Entity,
    record: &Entity,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    let invalid = |reason: &str| {
        vec![shape_error(
            format!("invalid form `{}`: {reason}", function.name),
            function.name_span,
            HELP,
        )]
    };
    if !function.params.is_empty() || record.fields.is_empty() {
        return Err(invalid("expected no parameters and at least one label"));
    }
    let mut names: BTreeSet<_> = owner
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut labels = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for field in Translator::constructor(function, "form")? {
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
        if normalized.is_empty() || !seen.insert(normalized) {
            return Err(invalid("blank or duplicate label"));
        }
        if !names.remove(field.name.as_str()) {
            return Err(invalid("unknown or repeated stored field"));
        }
        labels.insert(field.name.as_str(), text);
    }
    if !names.is_empty() {
        return Err(invalid("a stored field has no label"));
    }
    let mut descriptors = Vec::new();
    for field in &record.fields {
        let Some(text) = labels
            .remove(field.name.as_str())
            .filter(|_| field.ty == Ty::Str)
        else {
            return Err(invalid("expected one string field per stored field"));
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
