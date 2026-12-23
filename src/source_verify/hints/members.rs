//! Spelling advice uses the same receiver or payload as the failed lookup.
//! A partial scan could hide a tie. Refuse it instead of suggesting a prefix.
use super::{edit_distance, non_class_method_help, TypeTable};
use crate::ast::program_source::ProgramSource;
use crate::ast::{FieldDeclaration, RecordMatchPatternField, Type, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeSet;

const MAX_NAMES: usize = 128;
const MAX_NAME_BYTES: usize = 64;

// A single adjacent swap is one typo. Without this distinction,
// "widht" is equally distant from "width" and "weight".
fn adjacent_swap(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let Some(i) = left.iter().zip(right).position(|(a, b)| a != b) else {
        return false;
    };
    i + 1 < left.len()
        && left[i] == right[i + 1]
        && left[i + 1] == right[i]
        && left[i + 2..] == right[i + 2..]
}

fn nearest<'a>(name: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    if !(3..=MAX_NAME_BYTES).contains(&name.len()) {
        return None;
    }
    let mut best = None;
    let mut distance = (1 + name.len() / 5).min(2);
    let mut tied = false;
    for candidate in names {
        if candidate.len() > MAX_NAME_BYTES {
            continue;
        }
        let score = if adjacent_swap(name.as_bytes(), candidate.as_bytes()) {
            1
        } else {
            edit_distance(name.as_bytes(), candidate.as_bytes())
        };
        if score == 0 {
            return None;
        }
        if score < distance || (score == distance && best.is_none()) {
            best = Some(candidate);
            distance = score;
            tied = false;
        } else if score == distance {
            tied = true;
        }
    }
    best.filter(|_| !tied)
}

pub(in crate::source_verify) fn method(
    types: &TypeTable<'_>,
    class: &str,
    name: &str,
) -> Option<String> {
    if let Some(help) = non_class_method_help(types, class) {
        return Some(help);
    }
    let mut owner = types.declaration(class)?;
    let mut names = BTreeSet::new();
    let mut declared = Vec::new();
    let mut remaining = MAX_NAMES;
    // Each level costs one even when it declares no methods. A cycle,
    // missing parent or excessive chain cannot yield a partial answer.
    loop {
        let TypeDeclarationKind::Class { methods, .. } = &owner.kind else {
            return None;
        };
        remaining = remaining.checked_sub(1)?.checked_sub(methods.len())?;
        names.extend(
            methods
                .iter()
                .map(|method| method.name.as_str())
                .filter(|name| name.len() <= MAX_NAME_BYTES),
        );
        // The nearest class declares the method a call reaches.
        declared.extend(methods.iter());
        match &owner.extends {
            None => break,
            Some(Type::Named { name, .. }) => owner = types.declaration(name)?,
            Some(_) => return None,
        }
    }
    nearest(name, names.into_iter()).map(|candidate| {
        let line = declared
            .iter()
            .find(|method| method.name == candidate)
            .map(|method| format!("method {}", crate::typed_holes::signature(method)));
        crate::name_suggestions::with_line(format!("did you mean the method `{candidate}`?"), line)
    })
}

/// In constructors and patterns, look at the entire written list. A field
/// appearing later in the source is just as unavailable as an earlier one.
pub(in crate::source_verify) fn field<'a>(
    error: Diagnostic,
    name: &str,
    declared: Option<&[FieldDeclaration]>,
    supplied: impl ExactSizeIterator<Item = &'a str>,
) -> Diagnostic {
    let Some(fields) = declared else { return error };
    if error.help.is_some()
        || !(3..=MAX_NAME_BYTES).contains(&name.len())
        || fields.len() > MAX_NAMES
        || supplied.len() > MAX_NAMES
    {
        return error;
    }
    let mut used = BTreeSet::new();
    for supplied_name in supplied.filter(|name| name.len() <= MAX_NAME_BYTES) {
        if !used.insert(supplied_name) && supplied_name == name {
            return error;
        }
    }
    if fields.iter().any(|field| field.name == name) {
        return error;
    }
    let candidates = fields
        .iter()
        .map(|field| field.name.as_str())
        .filter(|candidate| !used.contains(candidate));
    match nearest(name, candidates) {
        Some(candidate) => {
            let line = fields
                .iter()
                .find(|field| field.name == candidate)
                .map(|field| format!("field {}: {}", field.name, field.ty));
            error.with_help(crate::name_suggestions::with_line(
                format!("did you mean the field `{candidate}`?"),
                line,
            ))
        }
        None => error,
    }
}

pub(in crate::source_verify) fn record_pattern(
    program: &dyn ProgramSource,
    owner: &str,
    item: &RecordMatchPatternField,
    declared: Option<&[FieldDeclaration]>,
    written: &[RecordMatchPatternField],
) -> Diagnostic {
    field(
        super::error(
            program,
            "SPX-M104",
            format!(
                "unknown or duplicate record pattern field `{}.{}`",
                owner, item.name
            ),
            item.span,
        ),
        &item.name,
        declared,
        written.iter().map(|field| field.name.as_str()),
    )
}
