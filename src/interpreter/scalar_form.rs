//! Functions of scalars, run from registers instead of the resolved tree.
//!
//! A function whose parameters, bindings and calls are all scalar is lowered
//! once in an evaluation to a [`machine::Form`]. A run of it gives the value,
//! the steps and the stage work that walking the source gives.
//!
//! The source stays the authority. Such a function has no effect, so a run can
//! be given up at any point: where the source fails, reaches a limit or ends in
//! a false clause, the form gives no answer and the source runs from its first
//! step. A status, its position and the last counted step are always those of
//! the source. Where single steps are watched, no form is used at all.
//!
//! A loop of a function that has no form can be one itself: see [`loops`].
//!
//! See `docs/INTERPRETER-V1.md`, "Scalar functions" and "Scalar loops".

use super::*;

mod loops;
mod lower;
mod machine;
#[cfg(test)]
mod tests;

pub(super) use loops::LoopRun;

/// A form calls at most this many different functions.
const MAX_FUNCTIONS: usize = 256;
/// Calls of a function without a loop or a call before it is worth lowering.
const CALLS_BEFORE_FORM: u8 = 16;

/// The forms of a function and of everything it calls, itself first.
pub(super) type Forms = Arc<[machine::Form]>;

/// What an evaluation knows about the form of one function.
#[derive(Clone)]
pub(super) enum ScalarForm {
    /// Called this often. A function that repeats nothing gets its form late.
    Called(u8),
    Ready(Forms),
    /// The function stays with its source.
    Source,
}

impl ScalarForm {
    pub(super) fn of(function: &ResolvedFunction) -> Self {
        if !lower::has_scalar_signature(function) {
            Self::Source
        } else if lower::repeats(function) {
            Self::Called(CALLS_BEFORE_FORM)
        } else {
            Self::Called(0)
        }
    }
}

/// The registers, and whether an earlier run was given up.
#[derive(Default)]
pub(super) struct ScalarRuns {
    machine: machine::Machine,
    /// The source is on its way to a failure or a limit. It must not try the
    /// form again for every call that leads there.
    given_up: bool,
    loops: loops::Loops,
}

fn word(value: &Value) -> Option<u64> {
    Some(match value {
        Value::Int(value) => *value as u64,
        Value::Int32(value) => i64::from(*value) as u64,
        Value::Uint8(value) => u64::from(*value),
        Value::Usize(value) => *value,
        Value::Char(value) => u64::from(*value),
        Value::Float64(value) => value.to_bits(),
        Value::Bool(value) => u64::from(*value),
        _ => return None,
    })
}

fn value(word: u64, ty: &ResolvedType) -> Option<Value> {
    Some(match ty {
        ResolvedType::I64 => Value::Int(word as i64),
        ResolvedType::I32 => Value::Int32(word as i32),
        ResolvedType::U8 => Value::Uint8(word as u8),
        ResolvedType::Usize => Value::Usize(word),
        ResolvedType::Char => Value::Char(word as u32),
        ResolvedType::F64 => Value::Float64(f64::from_bits(word)),
        ResolvedType::Bool => Value::Bool(word != 0),
        _ => return None,
    })
}

impl Evaluator<'_> {
    /// Whether nothing watches or meters single steps, calls or allocations.
    pub(super) fn runs_unwatched(&self) -> bool {
        self.trace_limit == 0
            && self.observer.is_none()
            && self.checked_allocation.is_none()
            && self.partition.is_none()
            && self.fused.is_idle()
            && matches!(self.cancellation, PreparedCancellation::Never)
            && matches!(self.resumption, resumable::Resumption::Refused)
            && !super::contract_trace::is_active()
    }

    /// Whether a form may run in a frame at `depth`.
    fn admits_forms(&self, depth: usize) -> bool {
        #[cfg(test)]
        if tests::SOURCE_ONLY.with(std::cell::Cell::get) {
            return false;
        }
        !self.frame_facts.scalar.given_up
            && self.runs_unwatched()
            // A form counts its steps in one sum and never reads the clock.
            && !private_deadline::is_active()
            && !measures::is_active()
            && !(depth == 0 && test_decision::is_active())
            && crate::bounded_output::active_remaining().is_none()
            && self
                .command_input
                .as_ref()
                .is_none_or(|state| state.hosted_budget.is_none())
    }

    fn form_limits(&self, depth: usize) -> Option<machine::Limits> {
        Some(machine::Limits {
            steps: self.budget.checked_sub(self.steps)? as u64,
            depth: depth + self.frame_facts.extra,
            max_depth: MAX_CALL_DEPTH,
        })
    }

    /// The value of a call of `function`, or `None` where its source has to run.
    pub(super) fn scalar_form(
        &mut self,
        form: ScalarForm,
        function: &ResolvedFunction,
        values: &[(ValueId, Value)],
        depth: usize,
    ) -> Option<Value> {
        if matches!(form, ScalarForm::Source)
            || values.len() != function.params.len()
            || !self.admits_forms(depth)
        {
            return None;
        }
        let forms = match form {
            ScalarForm::Ready(forms) => forms,
            ScalarForm::Called(calls) if calls < CALLS_BEFORE_FORM => {
                self.settle_scalar_form(function, ScalarForm::Called(calls + 1));
                return None;
            }
            _ => {
                let Some(forms) = self.scalar_forms(function) else {
                    self.settle_scalar_form(function, ScalarForm::Source);
                    return None;
                };
                self.settle_scalar_form(function, ScalarForm::Ready(Arc::clone(&forms)));
                forms
            }
        };
        let arguments = values
            .iter()
            .map(|(_, value)| word(value))
            .collect::<Option<Vec<_>>>()?;
        let limits = self.form_limits(depth)?;
        let carriers = loops::Carriers::default();
        let ran = self
            .frame_facts
            .scalar
            .machine
            .run(&forms, 0, &arguments, carriers, limits);
        let Some(ran) = ran.filter(|ran| self.semantic.take(ran.units)) else {
            self.frame_facts.scalar.given_up = true;
            return None;
        };
        self.steps += ran.steps as usize;
        #[cfg(test)]
        tests::ANSWERED.with(|answered| answered.set(answered.get() + 1));
        value(ran.value, &function.return_type)
    }

    /// The forms of `function` and of every function that it reaches.
    fn scalar_forms(&mut self, function: &ResolvedFunction) -> Option<Forms> {
        let mut forms = Vec::new();
        self.lower_reached(&mut vec![function], &mut forms)?;
        Some(forms.into())
    }
}

impl<'a> Evaluator<'a> {
    /// Append the forms of `reached` and of every function that these reach. The
    /// forms that are there already come first and call by the same numbers.
    fn lower_reached<'f>(
        &mut self,
        reached: &mut Vec<&'f ResolvedFunction>,
        forms: &mut Vec<machine::Form>,
    ) -> Option<()>
    where
        'a: 'f,
    {
        let first = forms.len();
        while let Some(function) = reached.get(forms.len() - first).copied() {
            let (frames, self_tail, _, _) = self.frame_facts(function);
            let form = lower::lower(
                function,
                self_tail.as_deref().unwrap_or_default(),
                frames as usize,
                &mut |execution| number(self.admitted.get(execution)?, reached, first),
            );
            forms.push(form.ok()?);
        }
        Some(())
    }
}

/// The number of the form of `callee`, which is reached from now on.
fn number<'f>(
    callee: &'f ResolvedFunction,
    reached: &mut Vec<&'f ResolvedFunction>,
    first: usize,
) -> Option<u32> {
    let known = reached
        .iter()
        .position(|known| std::ptr::eq(*known, callee));
    let index = known.unwrap_or_else(|| {
        reached.push(callee);
        reached.len() - 1
    });
    (index < MAX_FUNCTIONS).then_some((first + index) as u32)
}
