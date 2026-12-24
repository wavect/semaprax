//! `text = string_concat(text, more)` extends the owner in place.
//!
//! The native backend moves the first operand into the call. The evaluator keeps
//! the owner in its binding until the second operand is ready, so a failure in
//! that operand leaves the frame as an ordinary evaluation would.
use super::*;

impl Evaluator<'_> {
    /// Whether this assignment is the admitted same-owner String append. The
    /// answer is a property of the source site, so it is derived once for each.
    pub(super) fn is_string_append(
        &mut self,
        binding: &hir::ResolvedBinding,
        value: &ResolvedExpr,
    ) -> bool {
        binding.ty == ResolvedType::String
            && *self
                .string_appends
                .entry(value as *const ResolvedExpr as usize)
                .or_insert_with(|| {
                    matches!(&value.kind, ResolvedExprKind::Call { callee, .. }
                        if callee.as_str() == crate::string_ops::StringOp::Concat.id())
                        && crate::string_ops::is_same_owner_concat_hir(value, &binding.id)
                })
    }

    /// Steps and the materialization charge of the joined text are those of the
    /// ordinary call. Only the copy of the first operand is gone.
    pub(super) fn append_string(
        &mut self,
        binding: &hir::ResolvedBinding,
        value: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<(), Flow> {
        let ResolvedExprKind::Call { args, .. } = &value.kind else {
            return Err(Flow::Guard("String append is not a call"));
        };
        let [owner, more] = args.as_slice() else {
            return Err(Flow::Guard("String append arity"));
        };
        self.begin_expression(value, depth)?;
        self.charge()?;
        self.begin_expression(owner, depth)?;
        let more = match self.evaluate(more, environment, depth) {
            Ok(more) => more,
            Err(flow) => {
                if matches!(flow, Flow::Failure(_)) {
                    self.site_failure(value);
                }
                return Err(flow);
            }
        };
        match (environment.get_mut(&binding.id), more) {
            (Some(Value::String(text)), Value::String(more)) => {
                self.charge_utf8_join(text, &more)?;
                text.try_reserve(more.len())
                    .map_err(|_| super::string_operations::no_memory())?;
                text.push_str(&more);
                Ok(())
            }
            (Some(slot), Value::CheckedString(more)) => {
                let Value::CheckedString(text) = &*slot else {
                    return Err(Flow::Guard("checked String append owner is unavailable"));
                };
                let joined = self.checked_utf8(&[text.as_str(), more.as_str()])?;
                *slot = Value::CheckedString(joined);
                Ok(())
            }
            _ => Err(Flow::Guard("String append owner is unavailable")),
        }
    }
}
