//! Scalar projections of flat Copy record and class temporaries.
use super::*;
use crate::hir::{OwnershipMode, ResolvedProgram};

pub(super) fn admitted(program: &ResolvedProgram, expression: &ResolvedExpr) -> bool {
    let ResolvedExprKind::Project { base, field } = &expression.kind else {
        return false;
    };
    base.ownership == OwnershipMode::Value
        && expression.ownership == OwnershipMode::Value
        && flat_fields(&program.declarations, &base.ty).is_some_and(|fields| {
            fields
                .iter()
                .any(|item| item.id == *field && item.ty == expression.ty)
        })
}

// Keep this admission local to a scalar read; the collection profile accepts
// only identified records. Identities are internal to one evaluation, so a
// record or class written without `@id` reads like any other (#2909).
fn flat_fields<'a>(
    index: &'a hir::DeclarationIndex,
    ty: &ResolvedType,
) -> Option<&'a [hir::ResolvedFieldDeclaration]> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    let owner = index.declaration(declaration)?;
    if !matches!(
        owner.kind,
        hir::DeclarationKind::Record | hir::DeclarationKind::Class
    ) || owner.identity_origin == hir::IdentityOrigin::CompilerOwned
        || !arguments.is_empty()
        || !index.type_parameters(declaration)?.is_empty()
    {
        return None;
    }
    let fields = index.record_fields(declaration)?;
    ((1..=hir::copy_record_collection::MAX_FIELDS).contains(&fields.len())
        && fields
            .iter()
            .all(|item| crate::vec_ops::resolved_element_is_admitted(&item.ty)))
    .then_some(fields)
}

impl Evaluator<'_> {
    pub(super) fn evaluate_copy_projection(
        &mut self,
        expression: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let ResolvedExprKind::Project { base, field } = &expression.kind else {
            return Err(Flow::Guard("Copy projection shape"));
        };
        let Value::Record(record) = self.evaluate(base, environment, depth)? else {
            return Err(Flow::Guard("Copy projection carrier"));
        };
        let value = record
            .fields
            .iter()
            .find(|(id, _)| *id == field)
            .map(|(_, value)| value)
            .ok_or(Flow::Guard("Copy projection field"))?;
        self.clone_value(value)
    }
}
