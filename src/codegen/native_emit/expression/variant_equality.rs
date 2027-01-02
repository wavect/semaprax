//! Equality over Copy aggregates and case-tag tests over Copy variants:
//! payload-free variant equality, which compares two stored case tags,
//! structural equality, which also compares the fields of the active case, and
//! or-pattern arms over payload-free cases, which test the staged scrutinee's
//! tag against each alternative.

use super::*;

impl<'a, O: COutput> CEmitter<'a, O> {
    pub(super) fn emit_aggregate_equality(
        &mut self,
        op: BinaryOp,
        left: CValue,
        right: &ResolvedExpr,
        result_type: &ResolvedType,
    ) -> Result<CValue, Diagnostic> {
        if self.program.is_payload_free_variant(&left.ty) {
            return self.emit_case_equality(op, left, right, result_type);
        }
        if !self.program.is_structural_copy(&left.ty) {
            return Err(backend_error(
                "aggregate equality is outside structural Copy equality v1",
            ));
        }
        // The left value is complete before the right operand runs.
        let staged = self.temporary(&left.ty)?;
        self.line(&format!("{staged} = {};", left.code));
        let right = self.emit_expr(right)?;
        self.require_type(&right.ty, &left.ty, "aggregate equality right operand")?;
        self.require_type(
            result_type,
            &ResolvedType::Bool,
            "aggregate equality result",
        )?;
        let test = self.structural_test(&staged, &right.code, &left.ty)?;
        let temporary = self.temporary(&ResolvedType::Bool)?;
        let negate = if op == BinaryOp::Ne { "!" } else { "" };
        self.line(&format!("{temporary} = {negate}({test});"));
        Ok(CValue {
            code: temporary,
            ty: ResolvedType::Bool,
        })
    }

    /// A C expression that is true when two stored values are equal. `&&` and
    /// `||` read the payload of the active case only. `is_structural_copy`
    /// bounds the recursion and the length.
    fn structural_test(
        &self,
        left: &str,
        right: &str,
        ty: &ResolvedType,
    ) -> Result<String, Diagnostic> {
        if hir::is_scalar_resolved_type(ty) {
            return Ok(format!("({left}) == ({right})"));
        }
        if variant_declaration_id(self.program, ty)?.is_none() {
            let mut tests = Vec::new();
            for field in self.record_layout(ty)?.fields {
                if field.size != 0 {
                    let name = c_field_symbol(&field.field);
                    tests.push(self.structural_test(
                        &format!("({left}).{name}"),
                        &format!("({right}).{name}"),
                        &field.ty,
                    )?);
                }
            }
            return Ok(all_of(&tests));
        }
        let mut tests = vec![format!("({left}).spx_tag == ({right}).spx_tag")];
        if self.program.is_payload_free_variant(ty) {
            return Ok(all_of(&tests));
        }
        for case in &self.variant_layout(ty)?.cases {
            let symbol = c_case_symbol(&case.case);
            let mut payload = Vec::new();
            for field in case.fields.iter().filter(|field| field.size != 0) {
                let name = c_field_symbol(&field.field);
                payload.push(self.structural_test(
                    &format!("({left}).spx_payload.{symbol}.{name}"),
                    &format!("({right}).spx_payload.{symbol}.{name}"),
                    &field.ty,
                )?);
            }
            if !payload.is_empty() {
                tests.push(format!(
                    "(({left}).spx_tag != UINT32_C({}) || {})",
                    case.tag,
                    all_of(&payload)
                ));
            }
        }
        Ok(all_of(&tests))
    }

    fn emit_case_equality(
        &mut self,
        op: BinaryOp,
        left: CValue,
        right: &ResolvedExpr,
        result_type: &ResolvedType,
    ) -> Result<CValue, Diagnostic> {
        // Preserve the left value before the right operand can mutate its source.
        let staged = self.temporary(&left.ty)?;
        self.line(&format!("{staged} = {};", left.code));
        let right = self.emit_expr(right)?;
        self.require_type(&right.ty, &left.ty, "variant equality right operand")?;
        self.require_type(result_type, &ResolvedType::Bool, "variant equality result")?;
        let temporary = self.temporary(&ResolvedType::Bool)?;
        let operator = if op == BinaryOp::Eq { "==" } else { "!=" };
        self.line(&format!(
            "{temporary} = ({}.spx_tag {operator} {}.spx_tag);",
            staged, right.code
        ));
        Ok(CValue {
            code: temporary,
            ty: ResolvedType::Bool,
        })
    }

    /// Opens the guarded block of an or-pattern arm in a plain value variant
    /// match; the shared arm epilogue emits the value and closes it.
    pub(super) fn open_case_or_arm(
        &mut self,
        mode: hir::ResolvedMatchMode,
        layout: &VariantLayout,
        staged: &str,
        matched: &str,
        alternatives: &[hir::ResolvedMatchPattern],
    ) -> Result<(), Diagnostic> {
        if mode != hir::ResolvedMatchMode::Value {
            return Err(backend_error(
                "or-pattern arm requires a plain value variant match",
            ));
        }
        let mut tests = Vec::with_capacity(alternatives.len());
        for alternative in alternatives {
            let hir::ResolvedMatchPattern::Variant {
                variant,
                case,
                fields,
            } = alternative
            else {
                return Err(backend_error(
                    "or-pattern alternative is not a case pattern",
                ));
            };
            let case_layout = layout
                .case(case)
                .filter(|_| *variant == layout.variant && fields.is_empty())
                .ok_or_else(|| {
                    backend_error(format!("or-pattern references foreign case `{case}`"))
                })?;
            tests.push(format!("{staged}.spx_tag == UINT32_C({})", case_layout.tag));
        }
        self.line(&format!("if (!{matched} && ({})) {{", tests.join(" || ")));
        self.indent += 1;
        self.line(&format!("{matched} = true;"));
        Ok(())
    }
}

/// The conjunction in declaration order; a type without stored fields has one
/// value, so nothing can differ.
fn all_of(tests: &[String]) -> String {
    if tests.is_empty() {
        "true".to_owned()
    } else {
        format!("({})", tests.join(" && "))
    }
}
