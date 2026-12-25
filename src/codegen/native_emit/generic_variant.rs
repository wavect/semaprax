//! Copy only the active tag and Copy payload; canonical plans move owner leaves.
use super::*;
use crate::codegen::native_bytes::NativeBytesProducer as _;
impl<'a, O: COutput> CEmitter<'a, O> {
    pub(super) fn match_result_is_admitted(
        &self,
        expression: &ResolvedExpr,
        mode: hir::ResolvedMatchMode,
        scrutinee: &ResolvedType,
    ) -> bool {
        super::generic_record::match_result_is_admitted(self.program, self.function, expression)
            || hir::collection_outcome::match_join(&self.program.declarations, expression)
            || hir::generic_variant::match_result(
                self.program,
                self.function,
                mode,
                &expression.ty,
                expression.ownership,
            )
            || (mode == hir::ResolvedMatchMode::Value
                && crate::loop_calls::resolved_match_scrutinee_admitted(
                    &self.program.declarations,
                    scrutinee,
                )
                && ((expression.ownership == hir::OwnershipMode::Value
                    && (hir::is_scalar_resolved_type(&expression.ty)
                        || crate::variant_guards::flat_record_result(
                            &self.program.declarations,
                            scrutinee,
                            &expression.ty,
                        )
                        || crate::variant_guards::copy_variant(
                            &self.program.declarations,
                            &expression.ty,
                        )))
                    || (expression.ownership == hir::OwnershipMode::Own
                        && hir::collection_outcome::arm_owner_leaf(
                            &self.program.declarations,
                            &expression.ty,
                        ))))
    }

    pub(super) fn copy_variant_join_carrier(
        &mut self,
        target: &str,
        source: &str,
        ty: &ResolvedType,
    ) -> Result<(), Diagnostic> {
        let layout = self.variant_layout(ty)?;
        self.line(&format!("memset(&{target}, 0, sizeof({target}));"));
        self.line(&format!("{target}.spx_tag = {source}.spx_tag;"));
        for case in &layout.cases {
            self.line(&format!(
                "if ({source}.spx_tag == UINT32_C({})) {{",
                case.tag
            ));
            self.indent += 1;
            for field in &case.fields {
                if !is_direct_plan_owned(self.program, &field.ty) && field.size != 0 {
                    let member = format!(
                        "spx_payload.{}.{}",
                        c_case_symbol(&case.case),
                        c_field_symbol(&field.field)
                    );
                    self.line(&format!("{target}.{member} = {source}.{member};"));
                }
            }
            self.indent -= 1;
            self.line("}");
        }
        Ok(())
    }
    pub(super) fn finish_variant_join(
        &mut self,
        expression: &ResolvedExpr,
        carrier: &str,
    ) -> Result<(), Diagnostic> {
        if expression.ownership != crate::hir::OwnershipMode::Own
            || variant_declaration_id(self.program, &expression.ty)?.is_none()
        {
            return Ok(());
        }
        let layout = self.variant_layout(&expression.ty)?;
        let emitted = self
            .bytes_plan
            .ok_or_else(|| backend_error("owned variant join lacks cleanup plan"))?
            .apply_variant_join_continuation(&expression.id, carrier, &layout)?;
        for line in emitted.lines() {
            self.line(line);
        }
        Ok(())
    }
}
