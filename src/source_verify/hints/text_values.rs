//! What the refusal of a `str` where a `string` is stored, or of a value that
//! `string_format` does not write, says about the value.

use super::super::binding::Binding;
use super::super::private_names::type_name;
use super::{error, TypeTable};
use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, Type, TypeDeclaration};
use crate::diagnostic::Diagnostic;
use std::collections::HashMap;

/// The source text of a view that a message can repeat.
fn written(value: &Expr) -> String {
    match &value.kind {
        ExprKind::Var(name) => name.clone(),
        ExprKind::Project { base, field, .. } => match &base.kind {
            ExprKind::Var(name) => format!("{name}.{field}"),
            _ => "view".to_owned(),
        },
        _ => "view".to_owned(),
    }
}

/// The copy that a `string` takes from a `str`, or the conversion that a
/// `usize` takes from an `i64` name.
pub(in crate::source_verify) fn copy_help(
    expected: &Type,
    actual: &Type,
    value: &Expr,
) -> Option<String> {
    if (expected, actual) == (&Type::Usize, &Type::I64) {
        return matches!(value.kind, ExprKind::Var(_) | ExprKind::Project { .. }).then(|| {
            format!(
                "convert it with `usize_from_i64({})`, which fails for a negative value",
                written(value)
            )
        });
    }
    (*expected == Type::String && *actual == Type::Str).then(|| {
        format!(
            "a `str` is a view of a text that another value owns; copy it with \
             `string_from_str({})`",
            written(value)
        )
    })
}

/// Whether a value fills a text field of a recursive variant: a `string`, which
/// is read and copied into the node store, or the name that an arm of a `match`
/// gives to such a text, which the new node shares.
pub(in crate::source_verify) fn fills_node_text(
    actual: &Type,
    value: &Expr,
    bindings: &HashMap<String, Binding>,
) -> bool {
    match actual {
        Type::String => true,
        Type::Str => matches!(&value.kind, ExprKind::Var(name)
            if bindings.get(name).is_some_and(Binding::is_node_text)),
        _ => false,
    }
}

/// The type of a case field as the source spells it: `string` for a text field.
pub(in crate::source_verify) fn written_field(
    types: &TypeTable<'_>,
    declaration: &TypeDeclaration,
    ty: &Type,
) -> Type {
    if types.holds_node_text(declaration, ty) {
        Type::String
    } else {
        ty.clone()
    }
}

/// Branches or arms of which one yields a `string` and another a `str`.
pub(in crate::source_verify) fn branch_help(one: &Type, other: &Type) -> Option<String> {
    matches!(
        (one, other),
        (Type::String, Type::Str) | (Type::Str, Type::String)
    )
    .then(|| {
        "one value is a `string` and another a `str` view; declare the type, as in \
         `let text: string = …;`, or copy the view with `string_from_str(view)`"
            .to_owned()
    })
}

/// A text field of a borrowed record where a call takes the text itself.
pub(in crate::source_verify) fn borrowed_field_help(actual: &Type, value: &Expr) -> Option<String> {
    (*actual == Type::String).then(|| {
        format!(
            "the borrowed record keeps its text; copy it with \
             `string_from_str(string_as_str({}))`",
            written(value)
        )
    })
}

/// The refusal of value `index` of `string_format`.
pub(in crate::source_verify) fn format_value(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    index: usize,
    value: &Expr,
    actual: &Type,
) -> Diagnostic {
    let help = copy_help(&Type::String, actual, value).unwrap_or_else(|| match actual {
        Type::F64 => "an `f64` is written where the source spells its type: \
                      `let x: f64 = …;`, then pass `x`; in a Project `semaprax fmt .` also reads \
                      the records and results of other modules"
            .to_owned(),
        Type::Char => "write the character as text with `string_from_char(c)`".to_owned(),
        Type::I32 => "widen the number with `i64_from_i32(n)`".to_owned(),
        Type::Named { name, .. } if name == "Option" || name == "Result" => {
            "take the value out first, as in `let n = match o { Some(n) => n, None => 0, };`, and \
             pass `n`"
                .to_owned()
        }
        Type::Named { .. } => {
            "pass one field or element at a time, as in `row.count` or `values[0]`".to_owned()
        }
        _ => "make a `string` of the value first and pass that".to_owned(),
    });
    error(
        program,
        "SPX-T205",
        format!(
            "string_format value {index} must be i64, u8, usize, bool, f64, or own string, and \
             this one is {}",
            type_name(program, types, actual)
        ),
        value.span,
    )
    .with_help(help)
}
