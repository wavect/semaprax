//! Exact length-delimited equality without creating or transferring an owner.
use super::{BinaryOp, CEmitter, COutput, CValue, Diagnostic, ResolvedExpr, ResolvedType};

impl<'a, O: COutput> CEmitter<'a, O> {
    pub(super) fn emit_str_equality(
        &mut self,
        op: BinaryOp,
        left: &ResolvedExpr,
        right: &ResolvedExpr,
        result_type: &ResolvedType,
    ) -> Result<CValue, Diagnostic> {
        // Use the same immutable direct-place proof as str_byte_at. Inspect
        // each operand in its own scope, before emitting any later effects.
        // HIR loan validation keeps the backing live through the comparison.
        let left_checked = self.str_operand_is_checked(left);
        let left = self.emit_expr(left)?;
        let right_checked = self.str_operand_is_checked(right);
        let right = self.emit_expr(right)?;
        self.require_type(&left.ty, &ResolvedType::Str, "Str equality left")?;
        self.require_type(&right.ty, &ResolvedType::Str, "Str equality right")?;
        self.require_type(result_type, &ResolvedType::Bool, "Str equality result")?;
        let result = self.temporary(&ResolvedType::Bool)?;
        if !left_checked {
            self.line(&format!("spx_str_require_valid({});", left.code));
        }
        if !right_checked {
            self.line(&format!("spx_str_require_valid({});", right.code));
        }
        self.line(&format!(
            "{result} = {}({}.len == {}.len && ({}.len == 0 || memcmp({}.data, {}.data, (size_t){}.len) == 0));",
            if op == BinaryOp::Ne { "!" } else { "" },
            left.code, right.code, left.code, left.code, right.code, left.code,
        ));
        Ok(CValue {
            code: result,
            ty: ResolvedType::Bool,
        })
    }

    /// `left < right` by unsigned bytes, a text before every longer one that
    /// begins with it.
    pub(super) fn emit_str_ordering(
        &mut self,
        op: BinaryOp,
        left: CValue,
        right: &ResolvedExpr,
        result_type: &ResolvedType,
    ) -> Result<CValue, Diagnostic> {
        let right = self.emit_expr(right)?;
        self.require_type(&left.ty, &ResolvedType::Str, "Str ordering left")?;
        self.require_type(&right.ty, &ResolvedType::Str, "Str ordering right")?;
        self.require_type(result_type, &ResolvedType::Bool, "Str ordering result")?;
        let result = self.temporary(&ResolvedType::Bool)?;
        let (a, b, op) = (left.code, right.code, op.text());
        self.line(&format!("spx_str_require_valid({a});"));
        self.line(&format!("spx_str_require_valid({b});"));
        self.line(&format!(
            "{{ const uint64_t spx_shared_v1 = {a}.len < {b}.len ? {a}.len : {b}.len; \
             const int spx_order_v1 = spx_shared_v1 == UINT64_C(0) ? 0 : memcmp({a}.data, {b}.data, (size_t)spx_shared_v1); \
             {result} = spx_order_v1 != 0 ? spx_order_v1 {op} 0 : {a}.len {op} {b}.len; }}"
        ));
        Ok(CValue {
            code: result,
            ty: ResolvedType::Bool,
        })
    }
}
