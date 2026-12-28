//! Exact length-delimited comparison without creating or transferring an owner.
use super::{BinaryOp, CEmitter, COutput, CValue, Diagnostic, ResolvedExpr, ResolvedType};

impl<'a, O: COutput> CEmitter<'a, O> {
    pub(super) fn emit_str_comparison(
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
        let equality = matches!(op, BinaryOp::Eq | BinaryOp::Ne);
        let (lhs, rhs, output) = if equality {
            (
                "Str equality left",
                "Str equality right",
                "Str equality result",
            )
        } else {
            (
                "Str ordering left",
                "Str ordering right",
                "Str ordering result",
            )
        };
        self.require_type(&left.ty, &ResolvedType::Str, lhs)?;
        self.require_type(&right.ty, &ResolvedType::Str, rhs)?;
        self.require_type(result_type, &ResolvedType::Bool, output)?;
        let result = self.temporary(&ResolvedType::Bool)?;
        if !left_checked {
            self.line(&format!("spx_str_require_valid({});", left.code));
        }
        if !right_checked {
            self.line(&format!("spx_str_require_valid({});", right.code));
        }
        let (a, b) = (left.code, right.code);
        if equality {
            let negate = if op == BinaryOp::Ne { "!" } else { "" };
            self.line(&format!(
                "{result} = {negate}({a}.len == {b}.len && ({a}.len == 0 || memcmp({a}.data, {b}.data, (size_t){a}.len) == 0));"
            ));
        } else {
            // Compare unsigned bytes, with a proper prefix ordered first.
            let op = op.text();
            self.line(&format!(
                "{{ const uint64_t spx_shared_v1 = {a}.len < {b}.len ? {a}.len : {b}.len; \
                 const int spx_order_v1 = spx_shared_v1 == UINT64_C(0) ? 0 : memcmp({a}.data, {b}.data, (size_t)spx_shared_v1); \
                 {result} = spx_order_v1 != 0 ? spx_order_v1 {op} 0 : {a}.len {op} {b}.len; }}"
            ));
        }
        Ok(CValue {
            code: result,
            ty: ResolvedType::Bool,
        })
    }
}
