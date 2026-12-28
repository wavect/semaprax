//! Opt-in record of what one evaluation ran: steps and calls per function,
//! and the evaluated expressions. The evaluator only writes to it, so results,
//! step counts and failures are the same with and without a record.

use super::{Evaluator, Flow};
use crate::diagnostic::terminal_field;
use crate::hir::ExpressionId;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};

/// Interpreter cost of one function, without the functions it calls.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FunctionCost {
    pub steps: usize,
    pub calls: usize,
}

/// Everything recorded while one [`observe`] closure ran.
#[derive(Debug, Default)]
pub struct Observed {
    pub(crate) functions: BTreeMap<String, FunctionCost>,
    pub(crate) expressions: HashSet<ExpressionId>,
    keep_expressions: bool,
}

pub(crate) type Sink = Arc<Mutex<Observed>>;

thread_local! {
    static ACTIVE: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

impl Observed {
    /// The `limit` most expensive functions as text, by steps and then
    /// identity, or `None` when nothing was evaluated.
    pub fn step_profile(&self, limit: usize) -> Option<String> {
        if self.functions.is_empty() {
            return None;
        }
        let mut rows: Vec<_> = self.functions.iter().collect();
        rows.sort_by(|left, right| right.1.steps.cmp(&left.1.steps).then(left.0.cmp(right.0)));
        let total: usize = rows.iter().map(|(_, cost)| cost.steps).sum();
        let mut output = format!("step profile: {total} steps in {} functions\n", rows.len());
        let (shown, rest) = rows.split_at(limit.min(rows.len()));
        for (function, cost) in shown {
            writeln!(
                output,
                "{:>10} steps {:>8} calls  {}",
                cost.steps,
                cost.calls,
                terminal_field(function)
            )
            .unwrap();
        }
        if !rest.is_empty() {
            let steps: usize = rest.iter().map(|(_, cost)| cost.steps).sum();
            writeln!(output, "omitted: {} functions, {steps} steps", rest.len()).unwrap();
        }
        Some(output)
    }
}

struct Restore(Option<Sink>);

impl Drop for Restore {
    fn drop(&mut self) {
        adopt(self.0.take());
    }
}

/// Run `operation` and record every evaluation it starts on this thread or on
/// an evaluation thread it waits for.
pub fn observe<T>(keep_expressions: bool, operation: impl FnOnce() -> T) -> (T, Observed) {
    let sink = Arc::new(Mutex::new(Observed {
        keep_expressions,
        ..Observed::default()
    }));
    let restore = Restore(current());
    adopt(Some(Arc::clone(&sink)));
    let result = operation();
    drop(restore);
    let observed = std::mem::take(&mut *sink.lock().unwrap_or_else(PoisonError::into_inner));
    (result, observed)
}

/// Run `operation` without adding it to an active record.
pub fn unobserved<T>(operation: impl FnOnce() -> T) -> T {
    let _restore = Restore(current());
    adopt(None);
    operation()
}

/// The record of the calling thread, to hand to an evaluation thread.
pub(crate) fn current() -> Option<Sink> {
    ACTIVE.with(|active| active.borrow().clone())
}

pub(crate) fn adopt(sink: Option<Sink>) {
    ACTIVE.with(|active| *active.borrow_mut() = sink);
}

/// One evaluator's private record; it joins the shared one when dropped.
pub(super) struct Recorder {
    sink: Sink,
    indices: BTreeMap<String, usize>,
    costs: Vec<FunctionCost>,
    current: Option<usize>,
    expressions: Option<HashSet<ExpressionId>>,
}

pub(super) fn recorder() -> Option<Box<Recorder>> {
    let sink = current()?;
    let keep = sink
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keep_expressions;
    Some(Box::new(Recorder {
        sink,
        indices: BTreeMap::new(),
        costs: Vec::new(),
        current: None,
        expressions: keep.then(HashSet::new),
    }))
}

impl Recorder {
    pub(super) fn step(&mut self) {
        if let Some(index) = self.current {
            self.costs[index].steps += 1;
        }
    }

    pub(super) fn expression(&mut self, id: &ExpressionId) {
        if let Some(expressions) = &mut self.expressions {
            if !expressions.contains(id) {
                expressions.insert(id.clone());
            }
        }
    }

    fn enter(&mut self, function: &str) -> Option<usize> {
        let index = match self.indices.get(function) {
            Some(index) => *index,
            None => {
                let index = self.costs.len();
                self.indices.insert(function.to_owned(), index);
                self.costs.push(FunctionCost::default());
                index
            }
        };
        self.costs[index].calls += 1;
        self.current.replace(index)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let mut shared = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        for (function, index) in std::mem::take(&mut self.indices) {
            let cost = self.costs[index];
            let total = shared.functions.entry(function).or_default();
            total.steps += cost.steps;
            total.calls += cost.calls;
        }
        if let Some(expressions) = self.expressions.take() {
            shared.expressions.extend(expressions);
        }
    }
}

impl Evaluator<'_> {
    /// Attribute the steps of `frame` to `function`, then return to its caller.
    pub(super) fn observe_frame<T>(
        &mut self,
        function: &str,
        frame: impl FnOnce(&mut Self) -> Result<T, Flow>,
    ) -> Result<T, Flow> {
        let Some(observer) = &mut self.observer else {
            return frame(self);
        };
        let caller = observer.enter(function);
        let result = frame(self);
        if let Some(observer) = &mut self.observer {
            observer.current = caller;
        }
        result
    }
}
