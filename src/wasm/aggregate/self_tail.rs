//! Self tail calls as a branch to a loop around everything after call-depth
//! admission. See `hir::self_tail`.
use super::*;

impl Emitter<'_> {
    /// Opens the restart loop inside the shared status block. The loop is one
    /// more label between emitted code and that block.
    pub(super) fn enter_self_tail(&mut self) -> bool {
        self.self_tail = crate::hir::self_tail::sites(self.function);
        if self.self_tail.is_empty() {
            return false;
        }
        self.output.extend([0x03, 0x40]);
        self.status_exit_extra_depth += 1;
        true
    }

    pub(super) fn leave_self_tail(&mut self) {
        self.output.push(0x0b);
        self.status_exit_extra_depth -= 1;
    }

    /// Reads every evaluated argument before the first parameter changes.
    pub(super) fn emit_self_tail(
        &mut self,
        expr: &ResolvedExpr,
        values: &[Value],
    ) -> Result<Value, Diagnostic> {
        for value in values {
            self.require_scalar(value, &value_type(value).clone(), "self tail call argument")?;
            self.get_scalar(value);
        }
        for index in (0..values.len()).rev() {
            self.output.push(0x21);
            write_u32(self.output, index as u32);
        }
        // `status_exit_extra_depth` reaches the status block from inside one
        // uncounted `if`; the loop is two labels closer from here.
        self.output.push(0x0c);
        write_u32(
            self.output,
            self.control_depth + self.status_exit_extra_depth - 2,
        );
        Ok(Value::Scalar {
            local: self.plan.expr_scalar(expr)?,
            ty: expr.ty.clone(),
        })
    }
}
