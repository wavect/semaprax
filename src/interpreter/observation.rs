//! Opt-in record of what one evaluation ran: steps and calls per function,
//! the evaluated expressions, and the order of calls. The evaluator only writes to it, so results,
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
    call_limits: Option<CallLimits>,
    /// Digest of the source text that the traced evaluation runs.
    source: Option<String>,
    calls: Option<CallTrace>,
}

/// Most events that one call trace keeps.
pub const MAX_CALL_EVENTS: usize = 4096;
/// Most bytes of one call trace report, with its line feed.
pub const MAX_CALL_TRACE_BYTES: usize = 256 * 1024;
/// What the report may use around its events.
const CALL_TRACE_FRAME_BYTES: usize = 512;

#[derive(Clone, Copy, Debug)]
struct CallLimits {
    events: usize,
    event_bytes: usize,
}

/// The first calls of one evaluation in order, rendered without any value.
#[derive(Debug)]
struct CallTrace {
    limits: CallLimits,
    /// The kept events, separated by commas.
    events: String,
    kept: usize,
    omitted: usize,
    calls: usize,
    /// The numbers of the calls that have not ended.
    active: Vec<usize>,
}

impl CallTrace {
    fn new(limits: CallLimits) -> Self {
        Self {
            limits,
            events: String::new(),
            kept: 0,
            omitted: 0,
            calls: 0,
            active: Vec::new(),
        }
    }

    fn enter(&mut self, function: &str) {
        self.calls += 1;
        self.active.push(self.calls);
        self.record("enter", function, None);
    }

    fn leave(&mut self, function: &str, failure: Option<&Flow>) {
        let event = if failure.is_some() { "fail" } else { "return" };
        self.record(event, function, failure);
        self.active.pop();
    }

    /// Keep one event of the innermost call, or count it. After the first
    /// omitted event all others are omitted, so the kept ones are a prefix.
    #[inline(never)]
    fn record(&mut self, event: &str, function: &str, failure: Option<&Flow>) {
        let start = self.events.len();
        if self.omitted == 0
            && self.kept < self.limits.events
            && function.len() <= self.limits.event_bytes.saturating_sub(start)
        {
            if start > 0 {
                self.events.push(',');
            }
            write!(
                self.events,
                "{{\"event\":\"{event}\",\"call\":{},\"depth\":{},\"function\":",
                self.active.last().copied().unwrap_or(0),
                self.active.len().saturating_sub(1),
            )
            .unwrap();
            push_json_text(&mut self.events, function);
            if let Some(flow) = failure {
                let reason = match flow {
                    Flow::Failure(_) => "language_failure",
                    Flow::Exhausted => "fuel_exhausted",
                    Flow::DepthExceeded => "call_depth_exceeded",
                    Flow::Cancelled { .. } => "cancelled",
                    Flow::Utf8MaterializationLimitExceeded { .. } => "text_limit_exceeded",
                    Flow::Guard(_) | Flow::Residual(_) | Flow::Lexical(_) => "refused",
                };
                write!(self.events, ",\"reason\":\"{reason}\"").unwrap();
                if let Flow::Failure(status) = flow {
                    self.events.push_str(",\"domain_id\":");
                    push_json_text(&mut self.events, status.domain_id());
                    write!(self.events, ",\"code\":{}", status.code()).unwrap();
                }
            }
            self.events.push('}');
            if self.events.len() <= self.limits.event_bytes {
                self.kept += 1;
                return;
            }
            self.events.truncate(start);
        }
        self.omitted = self.omitted.saturating_add(1);
    }
}

/// A JSON string in printable ASCII, so that no identity controls a terminal.
/// It charges no active output budget, unlike `quote_json`.
fn push_json_text(output: &mut String, text: &str) {
    output.push('"');
    for character in text.chars() {
        match character {
            '"' | '\\' => output.extend(['\\', character]),
            ' '..='~' => output.push(character),
            _ => {
                for unit in character.encode_utf16(&mut [0; 2]) {
                    write!(output, "\\u{unit:04x}").unwrap();
                }
            }
        }
    }
    output.push('"');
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

    /// The `semaprax.call-trace.v1` line of the last evaluation, or `None` when
    /// no function of a bound source started.
    pub fn call_trace(&self) -> Option<String> {
        let (trace, source) = (self.calls.as_ref()?, self.source.as_ref()?);
        Some(format!(
            "{{\"schema\":\"semaprax.call-trace.v1\",\"source\":\"{source}\",\"limits\":{{\"events\":{},\"bytes\":{}}},\"events\":[{}],\"omitted\":{}}}\n",
            trace.limits.events,
            trace.limits.event_bytes + CALL_TRACE_FRAME_BYTES,
            trace.events,
            trace.omitted,
        ))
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
    let empty = Observed {
        keep_expressions,
        ..Observed::default()
    };
    observe_into(empty, operation)
}

/// As [`observe`], and keep the order of the first `events` call events, at
/// most [`MAX_CALL_EVENTS`]. The evaluated text is named by [`bind_source`].
pub fn observe_calls<T>(events: usize, operation: impl FnOnce() -> T) -> (T, Observed) {
    let empty = Observed {
        call_limits: Some(CallLimits {
            events: events.min(MAX_CALL_EVENTS),
            event_bytes: MAX_CALL_TRACE_BYTES - CALL_TRACE_FRAME_BYTES,
        }),
        ..Observed::default()
    };
    observe_into(empty, operation)
}

/// Name `source` as the text that the traced evaluation runs. Without an
/// active call trace nothing is computed.
pub fn bind_source(source: &str) {
    if let Some(sink) = current() {
        let mut shared = sink.lock().unwrap_or_else(PoisonError::into_inner);
        if shared.call_limits.is_some() {
            shared.source = Some(super::source_digest(source));
        }
    }
}

fn observe_into<T>(empty: Observed, operation: impl FnOnce() -> T) -> (T, Observed) {
    let sink = Arc::new(Mutex::new(empty));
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
    calls: Option<CallTrace>,
}

pub(super) fn recorder() -> Option<Box<Recorder>> {
    let sink = current()?;
    let (keep, call_limits) = {
        let shared = sink.lock().unwrap_or_else(PoisonError::into_inner);
        (shared.keep_expressions, shared.call_limits)
    };
    Some(Box::new(Recorder {
        sink,
        indices: BTreeMap::new(),
        costs: Vec::new(),
        current: None,
        expressions: keep.then(HashSet::new),
        calls: call_limits.map(CallTrace::new),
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
        if let Some(calls) = &mut self.calls {
            calls.enter(function);
        }
        self.current.replace(index)
    }

    fn leave(&mut self, function: &str, caller: Option<usize>, failure: Option<&Flow>) {
        if let Some(calls) = &mut self.calls {
            calls.leave(function, failure);
        }
        self.current = caller;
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
        // A second evaluation has its own order, so its trace replaces this.
        if let Some(calls) = self.calls.take().filter(|calls| calls.calls > 0) {
            shared.calls = Some(calls);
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
            observer.leave(function, caller, result.as_ref().err());
        }
        result
    }

    /// Record that a self tail call restarts the running frame of `function`.
    pub(super) fn observe_tail_call(&mut self, function: &str) {
        if let Some(calls) = self.observer.as_mut().and_then(|all| all.calls.as_mut()) {
            calls.record("tail_call", function, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(events: usize, event_bytes: usize) -> CallTrace {
        let mut trace = CallTrace::new(CallLimits {
            events,
            event_bytes,
        });
        trace.enter("a");
        trace.enter("b");
        trace.leave("b", None);
        trace.leave("a", Some(&Flow::Exhausted));
        trace
    }

    fn report(trace: CallTrace) -> String {
        let observed = Observed {
            source: Some(crate::interpreter::source_digest("")),
            calls: Some(trace),
            ..Observed::default()
        };
        observed.call_trace().unwrap()
    }

    #[test]
    fn a_call_trace_keeps_an_exact_prefix_under_both_limits() {
        let all = trace(4, 4096);
        assert_eq!((all.kept, all.omitted, all.calls), (4, 0, 2));
        let bytes = all.events.len();

        let exact = trace(4, bytes);
        assert_eq!((exact.events.as_str(), exact.omitted), (&*all.events, 0));
        for short in [trace(3, 4096), trace(4, bytes - 1)] {
            assert_eq!((short.kept, short.omitted), (3, 1));
            assert!(all.events.starts_with(&short.events));
        }

        // A short event after an omitted one would leave a hole.
        let mut hole = trace(0, 0);
        hole.limits = all.limits;
        hole.enter("c");
        assert_eq!((hole.kept, hole.omitted), (0, 5));
        assert!(hole.events.is_empty());
    }

    #[test]
    fn a_full_call_trace_stays_within_its_report_limit() {
        let event_bytes = MAX_CALL_TRACE_BYTES - CALL_TRACE_FRAME_BYTES;
        let mut full = CallTrace::new(CallLimits {
            events: MAX_CALL_EVENTS,
            event_bytes,
        });
        let name = "\u{1b}".repeat(100);
        for _ in 0..MAX_CALL_EVENTS {
            full.enter(&name);
            full.leave(&name, None);
        }
        assert!(full.kept < MAX_CALL_EVENTS);
        assert_eq!(full.kept + full.omitted, 2 * MAX_CALL_EVENTS);
        full.omitted = usize::MAX;
        let text = report(full);
        assert!(text.len() <= MAX_CALL_TRACE_BYTES, "{}", text.len());
        assert!(!text.contains('\u{1b}'));
        serde_json::from_str::<serde_json::Value>(&text).unwrap();
    }

    #[test]
    fn call_trace_identities_are_exact_ascii_json() {
        for name in ["app.\"x\"\\", "\u{1b}[2J\n\u{9b}", "é\u{202e}😀"] {
            let mut text = String::new();
            push_json_text(&mut text, name);
            assert!(text.bytes().all(|byte| (b' '..=b'~').contains(&byte)));
            assert_eq!(serde_json::from_str::<String>(&text).unwrap(), name);
        }
    }

    #[test]
    fn a_source_is_bound_only_for_a_call_trace() {
        let ((), plain) = observe(false, || bind_source("x"));
        assert!(plain.source.is_none() && plain.call_trace().is_none());
        let ((), traced) = observe_calls(1, || {
            bind_source("x");
            unobserved(|| bind_source("y"));
        });
        assert_eq!(traced.source, Some(crate::interpreter::source_digest("x")));
        // Nothing was evaluated.
        assert!(traced.call_trace().is_none());
    }
}
