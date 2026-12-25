//! An owning `Option` or `Result` in a record field (`docs/OWNED-STRING-RECORDS-V1.md`).
//!
//! The record owns the field as one leaf, whichever case it holds. The value
//! enters by construction and leaves by `match own` of the record, so a read in
//! place and a borrow of the field are refused here, before any engine sees one.
use super::super::binding::Binding;
use super::super::diagnostics::error;
use super::super::type_table::{owned_byte_prelude_instance_is_admitted, TypeTable};
use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, FieldDeclaration, ParamMode, Span, Type, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use std::collections::{HashMap, HashSet};

/// The source twin of `cleanup::sealed_outcome_lifecycle`.
pub(in crate::source_verify) fn sealed(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if owned_byte_prelude_instance_is_admitted(name, arguments))
}

/// `Row { id, note } => …`: every field, since an owned record gives all of them.
fn pattern(program: &dyn ProgramSource, types: &TypeTable<'_>, record: &Type) -> String {
    let names: Vec<&str> = types
        .record_fields(record)
        .into_iter()
        .flatten()
        .map(|field| field.name.as_str())
        .collect();
    format!(
        "{} {{ {} }} => …",
        super::super::private_names::type_name(program, types, record),
        names.join(", ")
    )
}

/// `row.note`, where the field has the owning type `ty`.
pub(in crate::source_verify) fn read_refusal(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    variables: Option<&HashMap<String, Binding>>,
    (base, record): (&Expr, &Type),
    (field, ty): (&str, &Type),
    span: Span,
) -> Option<Diagnostic> {
    if !sealed(ty) {
        return None;
    }
    let pattern = pattern(program, types, record);
    let record = super::super::private_names::type_name(program, types, record);
    let help = match &base.kind {
        ExprKind::Var(name)
            if variables
                .and_then(|variables| variables.get(name))
                .is_some_and(|binding| binding.mode == ParamMode::Borrow) =>
        {
            format!(
                "take the record itself, `{name}: own {record}`, and move its fields out: \
                 `match own {name} {{ {pattern} }}`"
            )
        }
        ExprKind::Var(name) => {
            format!("move the fields out of the record: `match own {name} {{ {pattern} }}`")
        }
        _ => format!(
            "name the record and move its fields out: `let row = {}; match own row {{ {pattern} }}`",
            crate::format::expr(base, 0)
        ),
    };
    Some(
        error(
            program,
            "SPX-O117",
            format!("field `{field}` owns its `{ty}`, which is not read in place"),
            span,
        )
        .with_help(help),
    )
}

/// The binding `note` of a `match borrow row { Row { id, note } => … }`.
pub(in crate::source_verify) fn borrow_refusal(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    record: &Type,
    (field, ty): (&str, &Type),
    span: Span,
) -> Option<Diagnostic> {
    sealed(ty).then(|| {
        error(
            program,
            "SPX-O117",
            format!("field `{field}` owns its `{ty}`, which `match borrow` does not lend"),
            span,
        )
        .with_help(format!(
            "take the record as `own` and move its fields out: `match own row {{ {} }}`; its \
             other fields are read as `row.name`",
            pattern(program, types, record)
        ))
    })
}

/// `note: string, has_note: bool`: the fields that say the same as `field` and
/// that a vector, an `Option` and a case hold.
fn spelled_out(field: &FieldDeclaration) -> String {
    let payload = match &field.ty {
        Type::Named { arguments, .. } if !arguments.contains(&Type::Bytes) => "string",
        _ => "Bytes",
    };
    format!("`{0}: {payload}, has_{0}: bool`", field.name)
}

/// The help for a `Vec` of the record `name` that has an owning outcome.
pub(in crate::source_verify) fn element_help(
    name: &str,
    fields: &[FieldDeclaration],
) -> Option<String> {
    let field = fields.iter().find(|field| sealed(&field.ty))?;
    Some(format!(
        "a vector does not store a row with an owning `{}`: write the field `{}` of `{name}` as \
         {}",
        field.ty,
        field.name,
        spelled_out(field)
    ))
}

/// The help for a `use type` of a record with an owning outcome, in a Project
/// whose modules are checked one by one.
pub(crate) fn import_help(fields: &[FieldDeclaration]) -> Option<String> {
    let field = fields.iter().find(|field| sealed(&field.ty))?;
    Some(format!(
        "modules that are linked one by one share no record with an owning `{}`: write the field \
         `{}` as {}; `check`, `run` and a native build of a Project without a `profile` join the \
         modules and accept the record",
        field.ty,
        field.name,
        spelled_out(field)
    ))
}

/// The first owning outcome in the record `root` or in a record inside it.
fn held<'t>(types: &TypeTable<'t>, root: &Type) -> Option<(&'t str, &'t FieldDeclaration)> {
    let mut pending = vec![root.clone()];
    let mut visited = HashSet::new();
    while let Some(ty) = pending.pop() {
        let Type::Named { name, .. } = &ty else {
            continue;
        };
        if !visited.insert(name.clone()) {
            continue;
        }
        let Some(declaration) = types.declaration(name) else {
            continue;
        };
        let TypeDeclarationKind::Record { fields } = &declaration.kind else {
            continue;
        };
        if let Some(field) = fields.iter().find(|field| sealed(&field.ty)) {
            return Some((declaration.name.as_str(), field));
        }
        pending.extend(fields.iter().rev().map(|field| field.ty.clone()));
    }
    None
}

/// The help for an `Option` or `Result` of a record that has an owning outcome.
pub(in crate::source_verify) fn payload_help(
    types: &TypeTable<'_>,
    outcome: &str,
    root: &Type,
) -> Option<String> {
    let (record, field) = held(types, root)?;
    Some(format!(
        "`{outcome}` holds no record with an owning `{}`: write the field `{}` of `{record}` as {}",
        field.ty,
        field.name,
        spelled_out(field)
    ))
}

/// The help for a case field that is an owning outcome or a record with one.
pub(in crate::source_verify) fn case_help(
    types: &TypeTable<'_>,
    declared: &FieldDeclaration,
) -> Option<String> {
    if sealed(&declared.ty) {
        return Some(format!(
            "a case holds no `{}`: write one case for each outcome, or the fields {}",
            declared.ty,
            spelled_out(declared)
        ));
    }
    let (record, field) = held(types, &declared.ty)?;
    Some(format!(
        "a case holds no record with an owning `{}`: write the fields of `{}` directly in the \
         case, with `{}` of `{record}` as {}",
        field.ty,
        declared.ty,
        field.name,
        spelled_out(field)
    ))
}

/// The help for a `match own row` whose arm gives the outcome itself.
pub(in crate::source_verify) fn arm_help(ty: &Type) -> Option<String> {
    sealed(ty).then(|| {
        "use the outcome inside the arm: `match own note { Some(x) => x, None => \"\", }` gives \
         its text, and `keep(note)` passes it to a function; an arm also gives a whole record"
            .to_owned()
    })
}
