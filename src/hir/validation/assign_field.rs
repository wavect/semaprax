//! Exact direct Copy-field mutation validation, relocated without policy changes.
use super::{
    hir_diagnostic_at_span, hir_error_at_span, DeclarationId, DeclarationKind, Diagnostic,
    HirValidator, ResolvedExpr, ResolvedType,
};
impl HirValidator<'_> {
    /// Whole-value assignment replaces a Copy scalar, or a record or variant
    /// made only of them; neither owns anything to release. A yielded
    /// response stays limited to scalar targets.
    pub(super) fn is_reassignable_copy(&self, ty: &ResolvedType, assigned: &ResolvedExpr) -> bool {
        crate::hir::is_scalar_resolved_type(ty)
            || (!matches!(assigned.kind, crate::hir::ResolvedExprKind::Yield { .. })
                && (crate::hir::copy_record_collection::reassignable(
                    &self.program.declarations,
                    ty,
                ) || crate::loop_calls::resolved_copy_class(&self.program.declarations, ty)))
    }

    /// Field Mutation v1 oracle check: the targeted field must exist on a
    /// record/class base, stay a Copy scalar or an outcome of Copy scalars, and
    /// match the assigned value's type exactly.
    pub(super) fn validate_assign_field(
        &self,
        target_ty: &ResolvedType,
        field: &DeclarationId,
        assigned: &ResolvedExpr,
        span: crate::ast::Span,
    ) -> Result<(), Diagnostic> {
        let ResolvedType::Nominal {
            declaration: owner,
            arguments,
        } = target_ty
        else {
            return Err(hir_error_at_span(
                span,
                "field assignment base is not a record",
            ));
        };
        if self
            .program
            .declarations
            .declaration(owner)
            .is_none_or(|item| {
                !matches!(item.kind, DeclarationKind::Record | DeclarationKind::Class)
            })
        {
            return Err(hir_error_at_span(
                span,
                "field assignment base is not a record",
            ));
        }
        let declared = self
            .program
            .declarations
            .record_fields(owner)
            .and_then(|fields| fields.iter().find(|item| &item.id == field))
            .map(|item| item.ty.clone())
            .ok_or_else(|| {
                hir_error_at_span(
                    span,
                    format!("record `{owner}` has no assignment field `{field}`"),
                )
            })?;
        let field_ty =
            crate::hir::substitute_type(&declared, owner, arguments).map_err(|diagnostic| {
                hir_error_at_span(
                    span,
                    format!("assignment field type substitution failed: {diagnostic}"),
                )
            })?;
        self.require_type(&field_ty, &assigned.ty, "field assignment")
            .map_err(|diagnostic| hir_diagnostic_at_span(diagnostic, span))?;
        if !crate::hir::is_scalar_resolved_type(&field_ty)
            && !crate::hir::generic_result::copy_outcome(&field_ty)
        {
            return Err(hir_error_at_span(
                span,
                "field mutation v1 supports only Copy scalar fields, and `Option` or `Result` fields of Copy scalars",
            ));
        }
        Ok(())
    }
}
