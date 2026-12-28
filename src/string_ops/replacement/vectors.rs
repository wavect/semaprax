//! Whole replacement of an owned `Vec<T>` (`docs/STRING-REPLACEMENT-V1.md`,
//! "An owned vector"). A vector is one owned leaf, as a text is, so it takes the
//! same reservation, guarded release and publication. An update that gives the
//! vector back, `v = vec_push<i64>(v, 1);`, keeps its own same-owner plan.
use crate::ast::{Expr, ExprKind, Type};
use crate::hir::{
    OwnershipMode, ResolvedBinding, ResolvedExpr, ResolvedExprKind, ResolvedType, ValueId,
};

pub(super) fn admitted(binding: &ResolvedBinding, value: &ResolvedExpr) -> bool {
    is_concrete(&binding.ty)
        && binding.ownership == OwnershipMode::Own
        && value.ownership == OwnershipMode::Own
        && value.ty == binding.ty
        && !gives_back(value, &binding.id)
}

/// A `Vec<T>` whose element names no type parameter.
pub(crate) fn is_concrete(ty: &ResolvedType) -> bool {
    let mut pending = match ty {
        ResolvedType::Nominal {
            declaration,
            arguments,
        } if declaration.as_str() == crate::prelude::VEC_ID && arguments.len() == 1 => {
            vec![&arguments[0]]
        }
        _ => return false,
    };
    while let Some(ty) = pending.pop() {
        match ty {
            ResolvedType::TypeParameter { .. } => return false,
            ResolvedType::Nominal { arguments, .. } => pending.extend(arguments),
            _ => {}
        }
    }
    true
}

/// The value is the binding itself, or a call that belongs to the same-owner
/// updates. An update of another vector, `v = vec_push<i64>(w, 1);`, stays
/// refused: it is more often a wrong name than a wish to give `w` away.
fn gives_back(value: &ResolvedExpr, owner: &ValueId) -> bool {
    let is_owner = |value: &ResolvedExpr| {
        matches!(&value.kind, ResolvedExprKind::Place(place)
            if place.root == *owner && place.projections.is_empty())
    };
    is_owner(value)
        || matches!(&value.kind, ResolvedExprKind::Call { callee, instance, args, .. }
            if (instance.is_some() && args.first().is_some_and(is_owner))
                || crate::vec_ops::by_id(callee.as_str())
                    .is_some_and(|op| op.reopens_same_owner()))
}

/// The same test on the source, for the binding `name` of type `ty`. The caller
/// knows that the value has this type and is owned.
pub(crate) fn admitted_source(value: &Expr, name: &str, ty: &Type) -> bool {
    let is_name = |value: &Expr| matches!(&value.kind, ExprKind::Var(word) if word == name);
    matches!(ty, Type::Named { name, arguments } if name == "Vec" && arguments.len() == 1)
        && !is_name(value)
        && !matches!(&value.kind, ExprKind::Call { name: callee, type_arguments, args }
            if (!type_arguments.is_empty() && args.first().is_some_and(is_name))
                || crate::vec_ops::by_name(callee).is_some_and(|op| op.reopens_same_owner()))
}
