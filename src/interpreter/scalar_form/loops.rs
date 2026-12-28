//! One loop as a scalar form, in a function that has none itself.
//!
//! The loop is lowered when everything that it evaluates is a scalar. The
//! scalars around it are the parameters of the form, and those that it assigns
//! are stored back when the form has ended. It may also read the elements of
//! vectors, of which the form holds the owner while it runs, and fields of
//! records.
//!
//! Until the form ends, nothing outside its registers has changed. So it can be
//! given up like the form of a function, and the source then runs from the test
//! at which the form began. A `return` in the loop ends the form: its variables
//! are stored back first, and then the source of the `return` runs.

use super::lower::{self, Outer, Return};
use super::*;
use crate::vec_ops::{self, VecOp};

/// Iterations of a loop before it is worth lowering.
pub(super) const ITERATIONS_BEFORE_FORM: u8 = 8;

/// What an evaluation knows about its loops, by the address of the condition.
/// The evaluator holds every function that it runs, closures included. The
/// identities are compared all the same.
pub(super) type Loops = HashMap<usize, KnownLoop>;

pub(super) struct KnownLoop {
    function: Option<usize>,
    condition: hir::ExpressionId,
    state: LoopState,
}

enum LoopState {
    /// This many iterations ran from the source.
    Counted(u8),
    Ready(Arc<Loop>),
    Source,
}

struct Loop {
    /// The loop itself, then every function that it calls.
    forms: Vec<machine::Form>,
    outer: Vec<Outer>,
    vectors: Vec<(hir::Place, ResolvedType)>,
    fields: Vec<vec_field::FieldRead>,
    returns: Vec<Return>,
}

/// What became of a loop before one of its tests.
pub(in crate::interpreter) enum LoopRun {
    /// The source runs one iteration. Ask again before the next.
    Later,
    /// The source runs the rest.
    Source,
    Ended(Result<(), Flow>),
}

/// The vectors and fields that a loop reads. A read is `None` where the source
/// would fail.
#[derive(Clone, Copy, Default)]
pub(super) struct Carriers<'r> {
    vectors: &'r [Arc<owned_vec::OwnedVecValue>],
    fields: &'r [vec_field::FieldRead],
}

impl Carriers<'_> {
    pub(super) fn length(&self, vector: u8) -> Option<u64> {
        Some(self.vectors.get(usize::from(vector))?.values.len() as u64)
    }

    fn item(&self, vector: u8, index: u64) -> Option<&Value> {
        let vector = self.vectors.get(usize::from(vector))?;
        vector.values.get(usize::try_from(index).ok()?)
    }

    pub(super) fn element(&self, vector: u8, index: u64) -> Option<u64> {
        word(self.item(vector, index)?)
    }

    fn row(&self, vector: u8, index: u64) -> Option<&owned_vec::OwnedVecValue> {
        let Value::Vec(row) = self.item(vector, index)? else {
            return None;
        };
        let declared = &self.vectors.get(usize::from(vector))?.element;
        vec_ops::resolved_vec_matches(declared, &row.element).then_some(row)
    }

    pub(super) fn row_length(&self, vector: u8, index: u64) -> Option<u64> {
        Some(self.row(vector, index)?.values.len() as u64)
    }

    pub(super) fn cell(&self, vector: u8, index: u64, column: u64) -> Option<u64> {
        let row = self.row(vector, index)?;
        word(row.values.get(usize::try_from(column).ok()?)?)
    }

    pub(super) fn field(&self, vector: u8, index: u64, field: u8) -> Option<u64> {
        let Value::Record(row) = self.item(vector, index)? else {
            return None;
        };
        word(self.fields.get(usize::from(field))?.value(row)?)
    }
}

/// The value at `place`, where it stays.
fn at<'e>(environment: &'e Environment, place: &hir::Place) -> Option<&'e Value> {
    let mut value = environment.get(&place.root)?;
    for projection in &place.projections {
        let (hir::PlaceProjection::Field(field), Value::Record(record)) = (projection, value)
        else {
            return None;
        };
        value = record.fields.get(field)?;
    }
    Some(value)
}

impl<'a> Evaluator<'a> {
    /// Runs a loop from its next test to its end, if it has a form.
    pub(in crate::interpreter) fn scalar_loop(
        &mut self,
        condition: &ResolvedExpr,
        body: &ResolvedExpr,
        latch: Option<&hir::LoopLatchKind>,
        environment: &mut Environment,
        depth: usize,
    ) -> LoopRun {
        if environment.slot_views || !self.admits_forms(depth) {
            return LoopRun::Source;
        }
        let function = environment.slot_function;
        let address = condition as *const ResolvedExpr as usize;
        let known = self.frame_facts.scalar.loops.entry(address);
        let known = known.or_insert_with(|| KnownLoop {
            function,
            condition: condition.id.clone(),
            state: LoopState::Counted(0),
        });
        if known.function != function || known.condition != condition.id {
            return LoopRun::Source;
        }
        let enough = ITERATIONS_BEFORE_FORM;
        #[cfg(test)]
        let enough = tests::ITERATIONS.with(std::cell::Cell::get);
        let form = match &mut known.state {
            LoopState::Source => return LoopRun::Source,
            LoopState::Counted(iterations) if *iterations < enough => {
                *iterations += 1;
                return LoopRun::Later;
            }
            LoopState::Counted(_) => None,
            LoopState::Ready(form) => Some(Arc::clone(form)),
        };
        let form = form.or_else(|| {
            let form = self.lowered_loop(condition, body, latch).map(Arc::new);
            if let Some(known) = self.frame_facts.scalar.loops.get_mut(&address) {
                known.state = form.clone().map_or(LoopState::Source, LoopState::Ready);
            }
            form
        });
        form.and_then(|form| self.run_loop(&form, body, environment, depth))
            .map_or(LoopRun::Source, LoopRun::Ended)
    }

    fn lowered_loop(
        &mut self,
        condition: &ResolvedExpr,
        body: &ResolvedExpr,
        latch: Option<&hir::LoopLatchKind>,
    ) -> Option<Loop> {
        let mut reached = Vec::new();
        let lowered = lower::lower_loop(condition, body, latch, &mut |execution| {
            number(self.admitted.get(execution)?, &mut reached, 1)
        });
        let lowered = lowered.ok()?;
        let reads = lowered.reads;
        for (op, element) in &reads.operations {
            let nested = matches!(op, VecOp::Cell | VecOp::RowLen);
            if !hir::owned_leaf_collection::vec_operation_admitted(self.declarations, *op, element)
                || nested && !vec_ops::resolved_copy_vec(element)
            {
                return None;
            }
        }
        let fields = reads.fields.iter().map(|(element, field)| {
            vec_field::FieldRead::of(self.declarations, element, field, false)
        });
        let fields = fields.collect::<Option<Vec<_>>>()?;
        let mut forms = vec![lowered.form];
        self.lower_reached(&mut reached, &mut forms)?;
        Some(Loop {
            forms,
            outer: lowered.outer,
            vectors: reads.vectors,
            fields,
            returns: lowered.returns,
        })
    }

    /// `None` when the source has to run, for which nothing has changed.
    fn run_loop(
        &mut self,
        form: &Loop,
        body: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Option<Result<(), Flow>> {
        let arguments = form.outer.iter().map(|outer| {
            let value = at(environment, &outer.place)?;
            owned_vec::scalar_value_matches_type(value, &outer.ty)
                .then(|| word(value))
                .flatten()
        });
        let arguments = arguments.collect::<Option<Vec<_>>>()?;
        let vectors = form.vectors.iter().map(|(place, element)| {
            let Value::Vec(vector) = at(environment, place)? else {
                return None;
            };
            (vector.element == *element).then(|| Arc::clone(vector))
        });
        let vectors = vectors.collect::<Option<Vec<_>>>()?;
        let carriers = Carriers {
            vectors: &vectors,
            fields: &form.fields,
        };
        let limits = self.form_limits(depth)?;
        let runs = &mut self.frame_facts.scalar;
        let ran = runs
            .machine
            .run(&form.forms, 0, &arguments, carriers, limits);
        // The first unit is that of a frame, which a loop does not enter.
        let Some(ran) = ran.filter(|ran| self.semantic.take(ran.units - 1)) else {
            self.frame_facts.scalar.given_up = true;
            return None;
        };
        // An owner that is held twice cannot be changed.
        drop(vectors);
        self.steps += ran.steps as usize;
        #[cfg(test)]
        tests::LOOPS.with(|loops| loops.set(loops.get() + 1));
        let registers = self.frame_facts.scalar.machine.registers();
        for (outer, register) in form.outer.iter().zip(registers) {
            if outer.assigned {
                let stored =
                    value(*register, &outer.ty).zip(environment.get_mut(&outer.place.root));
                let Some((value, variable)) = stored else {
                    return Some(Err(Flow::Guard("scalar loop variable is unavailable")));
                };
                *variable = value;
            }
        }
        let Some(exit) = (ran.value as usize).checked_sub(1) else {
            return Some(Ok(()));
        };
        let exit = form.returns.get(exit);
        let source = exit.and_then(|exit| returning(body, &exit.expression));
        let Some((exit, source)) = exit.zip(source) else {
            return Some(Err(Flow::Guard("scalar loop has no such return")));
        };
        let base = environment.len();
        let temporary_base = lexical_temporary::checkpoint(environment);
        for (id, ty, register) in &exit.bindings {
            let word = self.frame_facts.scalar.machine.registers()[usize::from(*register)];
            let Some(value) = value(word, ty) else {
                return Some(Err(Flow::Guard("scalar loop binding has no value")));
            };
            environment.push((id.clone(), value));
        }
        let outcome = self.evaluate(source, environment, depth);
        // As the blocks around the `return` do.
        environment.truncate(base);
        lexical_temporary::truncate(environment, temporary_base);
        Some(match outcome {
            Ok(_) => Err(Flow::Guard("return in a scalar loop did not leave it")),
            Err(flow) => Err(flow),
        })
    }
}

/// The `return` with this identity in the body of a lowered loop.
fn returning<'e>(body: &'e ResolvedExpr, id: &hir::ExpressionId) -> Option<&'e ResolvedExpr> {
    let mut pending = vec![body];
    while let Some(expression) = pending.pop() {
        if expression.id == *id {
            return Some(expression);
        }
        push_child_expressions(expression, &mut pending);
    }
    None
}
