//! Actor inputs have the same meaning for default and entity permissions.
use super::{shape_error, Bound, Diagnostic, Entity, Function, Span, Ty};

pub(super) fn actor(account: &Entity, name: &str, ty: &Ty) -> Option<String> {
    if name == "me" && *ty == Ty::Int {
        return Some("u.id".to_owned());
    }
    let field = name.strip_prefix("my_")?;
    account
        .fields
        .iter()
        .any(|f| f.name == field && f.ty == *ty)
        .then(|| format!("u.{field}"))
}

pub(super) type Input = (String, Ty, Span);

/// Only a default selected for a row can be ambiguous on that row.
pub(super) fn inputs(function: &Function, bound: &[Bound]) -> Vec<Input> {
    function
        .params
        .iter()
        .zip(bound)
        .filter(|(_, b)| !b.field)
        .map(|(p, b)| (b.name.clone(), b.ty.clone(), p.span))
        .collect()
}

pub(super) fn ambiguous(entity: &str, name: &str, span: Span) -> Diagnostic {
    shape_error(
        format!("permission input `{name}` could name both a field of `{entity}` and the signed-in account"),
        span,
        "rename the stored field so the policy distinguishes the row from the account",
    )
}
