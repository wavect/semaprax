//! Self tail calls as a jump past call-depth admission. See `hir::self_tail`.
use super::*;

impl<O: COutput> CEmitter<'_, O> {
    /// Places the restart label before the semantic charge and preconditions,
    /// which therefore run again for every restarted call.
    pub(super) fn enter_self_tail(&mut self) {
        self.self_tail = hir::self_tail::sites(self.function)
            .into_iter()
            .map(|site| site.id.clone())
            .collect();
        if !self.self_tail.is_empty() {
            self.label("spx_self_tail");
        }
    }

    /// Evaluates every argument before the first parameter changes.
    pub(super) fn emit_self_tail(
        &mut self,
        expr: &ResolvedExpr,
        args: &[ResolvedExpr],
    ) -> Result<CValue, Diagnostic> {
        let function = self.function;
        let mut staged = Vec::with_capacity(args.len());
        for (argument, param) in args.iter().zip(&function.params) {
            let value = self.emit_expr(argument)?;
            self.require_type(&value.ty, &param.ty, "self tail call argument")?;
            let temporary = self.temporary(&param.ty)?;
            self.line(&format!("{temporary} = {};", value.code));
            staged.push(temporary);
        }
        // Declared before the jump so the enclosing expression, which no path
        // reaches, still names a value of the call's type.
        let result = self.temporary(&expr.ty)?;
        for (index, temporary) in staged.iter().enumerate() {
            self.line(&format!("spx_param_{index} = {temporary};"));
        }
        self.line("goto spx_self_tail;");
        Ok(CValue {
            code: result,
            ty: expr.ty.clone(),
        })
    }
}
