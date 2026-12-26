//! `text = string_concat(text, more)` extends the owner in place, and so does
//! `text = text + a + b`, whose first operand is such a join itself.
//!
//! The native backend moves the first operand into the call. The evaluator keeps
//! the owner in its binding until the second operand is ready, so a failure in
//! that operand leaves the frame as an ordinary evaluation would.
use super::*;

/// How many joins, each the first operand of the next, start with a move of
/// `owner`; 0 when `value` is something else or another operand names `owner`.
fn joins(value: &ResolvedExpr, owner: &ValueId) -> u32 {
    let (mut outer, mut at) = (Vec::new(), value);
    while let ResolvedExprKind::Call { callee, args, .. } = &at.kind {
        let [first, more] = args.as_slice() else {
            return 0;
        };
        if callee.as_str() != crate::string_ops::StringOp::Concat.id() {
            return 0;
        }
        if matches!(first.kind, ResolvedExprKind::Place(_)) {
            let named = format!("{owner:?}");
            let admitted = crate::string_ops::is_same_owner_concat_hir(at, owner)
                && !outer
                    .iter()
                    .any(|more: &&ResolvedExpr| format!("{more:?}").contains(&named));
            return if admitted { outer.len() as u32 + 1 } else { 0 };
        }
        outer.push(more);
        at = first;
    }
    0
}

/// From this length on a joined text gets room for more, so that a text which
/// many joins extend is not copied by each of them.
const GROWS_FROM: usize = 4096;

/// `text` with `more` at its end, in the room of `text` where that suffices.
pub(super) fn extended(mut text: String, more: &str) -> Result<String, Flow> {
    let reserved = if text.len() < GROWS_FROM {
        text.try_reserve_exact(more.len())
    } else {
        text.try_reserve(more.len())
    };
    reserved.map_err(|_| super::string_operations::no_memory())?;
    text.push_str(more);
    Ok(text)
}

impl Evaluator<'_> {
    /// The text that `expression` reads for the last time, without the copy of
    /// an ordinary read. A watched evaluation counts and shows that copy.
    pub(super) fn take_last_text(
        &self,
        expression: &ResolvedExpr,
        place: &hir::Place,
        environment: &mut Environment,
    ) -> Option<Value> {
        let site = expression as *const ResolvedExpr as usize;
        if expression.ty != ResolvedType::String
            || self.in_contract
            || !self.frame_facts.last_text_reads.contains(&site)
            || self.is_watched()
        {
            return None;
        }
        let text = environment.get_mut(&place.root)?;
        matches!(text, Value::String(_)).then(|| std::mem::replace(text, Value::Moved))
    }

    /// Whether this assignment appends to its own String. The answer is a
    /// property of the source site, so it is derived once for each. Several
    /// joins copy the owner first in an ordinary evaluation, which a watched
    /// one has to show.
    pub(super) fn is_string_append(
        &mut self,
        binding: &hir::ResolvedBinding,
        value: &ResolvedExpr,
    ) -> bool {
        if binding.ty != ResolvedType::String {
            return false;
        }
        let joins = *self
            .string_appends
            .entry(value as *const ResolvedExpr as usize)
            .or_insert_with(|| joins(value, &binding.id));
        joins == 1 || joins > 1 && !self.is_watched()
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
        self.begin_expression(value, depth)?;
        let outcome = self.append_operands(binding, value, environment, depth);
        if matches!(outcome, Err(Flow::Failure(_))) {
            self.site_failure(value);
        }
        outcome
    }

    fn append_operands(
        &mut self,
        binding: &hir::ResolvedBinding,
        value: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<(), Flow> {
        let ResolvedExprKind::Call { args, .. } = &value.kind else {
            return Err(Flow::Guard("String append is not a call"));
        };
        let [first, more] = args.as_slice() else {
            return Err(Flow::Guard("String append arity"));
        };
        self.charge()?;
        if matches!(first.kind, ResolvedExprKind::Place(_)) {
            self.begin_expression(first, depth)?;
            return self.append_operand(binding, more, environment, depth);
        }
        let Some(Value::String(text)) = environment.get(&binding.id) else {
            return Err(Flow::Guard("String append owner is unavailable"));
        };
        let length = text.len();
        let outcome = self
            .append_string(binding, first, environment, depth)
            .and_then(|()| self.append_operand(binding, more, environment, depth));
        if outcome.is_err() {
            // The joins before the failure were never assigned.
            if let Some(Value::String(text)) = environment.get_mut(&binding.id) {
                text.truncate(length);
            }
        }
        outcome
    }

    fn append_operand(
        &mut self,
        binding: &hir::ResolvedBinding,
        more: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<(), Flow> {
        let more = self.evaluate(more, environment, depth)?;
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

#[cfg(test)]
mod tests;
