//! The ordered effect calls of one evaluation on declared inputs, for
//! `semaprax test <file> --against <file>` and the `@expect_…call…` attributes.
//!
//! A call is noted when the program makes it, before its answer. Nothing is
//! noted outside [`observe`], and noting changes no value, step or status.

use std::cell::RefCell;

use super::command_journal::{JournalCall, MAX_JOURNAL_BYTES, MAX_JOURNAL_CALLS};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EffectOperand {
    Number(u64),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectCall {
    pub operation: &'static str,
    pub operands: Vec<EffectOperand>,
}

#[derive(Clone, Debug, Default, Eq)]
pub struct EffectTrace {
    pub calls: Vec<EffectCall>,
    /// A call beyond the bounds of a recording was made and not kept.
    pub truncated: bool,
    /// An operation that reads bytes as text refused them.
    pub not_utf8: bool,
    bytes: usize,
    /// Indexed like calls, extended only through the last successful read.
    read_answers: Vec<Option<bool>>,
}

// Answer metadata is for inspecting one run. Existing comparisons describe
// calls and their operands, regardless of the answers supplied to the run.
impl PartialEq for EffectTrace {
    fn eq(&self, other: &Self) -> bool {
        self.calls == other.calls
            && self.truncated == other.truncated
            && self.not_utf8 == other.not_utf8
            && self.bytes == other.bytes
    }
}

impl EffectTrace {
    /// Whether a successful file_read, file_read_text or stdin_read was empty.
    /// A failed or unrecorded read and every other operation have no answer.
    pub(crate) fn read_empty(&self, index: usize) -> Option<bool> {
        self.read_answers.get(index).copied().flatten()
    }
}

/// Capture the next call index after evaluating the arguments. Never infer
/// the read from the operation label (file_status shares one), or attach an
/// unrecorded answer to the last retained call when the trace fills.
pub(super) struct PendingRead(Option<usize>);

pub(super) fn pending_read() -> PendingRead {
    PendingRead(ACTIVE.with(|active| active.borrow().as_ref().map(|trace| trace.calls.len())))
}

impl PendingRead {
    pub(super) fn answered(self, empty: bool) {
        let Some(index) = self.0 else {
            return;
        };
        ACTIVE.with(|active| {
            let mut active = active.borrow_mut();
            if let Some(trace) = active.as_mut().filter(|trace| index < trace.calls.len()) {
                if trace.read_answers.len() <= index {
                    trace.read_answers.resize(index + 1, None);
                }
                trace.read_answers[index] = Some(empty);
            }
        });
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<EffectTrace>> = const { RefCell::new(None) };
}

/// Run `run` on this thread and collect the effect calls it makes.
pub(crate) fn observe<T>(run: impl FnOnce() -> T) -> (T, EffectTrace) {
    ACTIVE.with(|active| *active.borrow_mut() = Some(EffectTrace::default()));
    let value = run();
    let trace = ACTIVE.with(|active| active.borrow_mut().take());
    (value, trace.unwrap_or_default())
}

/// Note one call. `operands` runs only while an evaluation is observed.
pub(crate) fn note(operation: &'static str, operands: impl FnOnce() -> Vec<EffectOperand>) {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let Some(trace) = active.as_mut().filter(|trace| !trace.truncated) else {
            return;
        };
        let operands = operands();
        let bytes: usize = operands
            .iter()
            .map(|operand| match operand {
                EffectOperand::Number(_) => 0,
                EffectOperand::Bytes(bytes) => bytes.len(),
            })
            .sum();
        trace.bytes = trace.bytes.saturating_add(bytes);
        if trace.calls.len() >= MAX_JOURNAL_CALLS || trace.bytes > MAX_JOURNAL_BYTES {
            trace.truncated = true;
            return;
        }
        trace.calls.push(EffectCall {
            operation,
            operands,
        });
    });
}

/// Note that the operation which now fails read bytes that are not UTF-8.
pub(super) fn note_not_utf8() {
    ACTIVE.with(|active| {
        if let Some(trace) = active.borrow_mut().as_mut() {
            trace.not_utf8 = true;
        }
    });
}

pub(super) fn is_active() -> bool {
    ACTIVE.with(|active| active.borrow().is_some())
}

/// Note a call that the journal of a hosted command also describes.
pub(super) fn note_journaled(call: JournalCall) {
    let operation = call.name();
    note(operation, || match call {
        JournalCall::ArgsLen | JournalCall::StdinRead | JournalCall::ClockRead { .. } => Vec::new(),
        JournalCall::ArgUtf8 { index } => vec![EffectOperand::Number(index)],
        JournalCall::StdoutWrite(bytes) | JournalCall::StderrWrite(bytes) => {
            vec![EffectOperand::Bytes(bytes)]
        }
        JournalCall::FileRead { path, max, .. } => {
            vec![EffectOperand::Bytes(path), EffectOperand::Number(max)]
        }
    });
}
