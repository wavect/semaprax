//! Compare the ordered effect calls of two programs on the same declared
//! inputs (`docs/PROJECT-TEST-CASES-V1.md`, "Compare two versions").
//!
//! The two sequences are walked together. The first call that differs and that
//! no exception names is the witness; nothing after it is judged. The result of
//! the run is the last entry of each sequence.

use super::{interpret_with, shown, DeclaredTest, TestOutcome};
use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;
use crate::interpreter::effect_trace::{EffectCall, EffectOperand};
use crate::interpreter::source_command::CommandSteps;

/// The operation name of the last entry, which is not a call.
pub const RESULT: &str = "result";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    /// Both versions make the call, with other operands.
    Changed,
    /// Only the second version makes it.
    Added,
    /// Only the first version makes it.
    Removed,
}

impl Change {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Added => "added",
            Self::Removed => "removed",
        }
    }
}

/// One intended difference: `<case-id>:<position>:<operation>:<change>`.
///
/// The case is the test's identity, followed by `#<run>` when its declared
/// inputs have several answers. [`compare`] takes the name to match.
/// The position counts from one: in the second version for `added`, otherwise
/// in the first.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Exception {
    pub case: String,
    pub position: usize,
    pub operation: String,
    pub change: Change,
}

impl Exception {
    pub fn parse(text: &str) -> Option<Self> {
        // An identity can hold a colon; the other parts cannot.
        let mut parts = text.rsplitn(4, ':');
        let change = match parts.next()? {
            "changed" => Change::Changed,
            "added" => Change::Added,
            "removed" => Change::Removed,
            _ => return None,
        };
        let operation = parts.next()?;
        let position = parts.next()?;
        let case = parts.next()?;
        let number: usize = position.parse().ok()?;
        if number == 0
            || number.to_string() != position
            || operation.is_empty()
            || case.is_empty()
            || (operation == RESULT && change != Change::Changed)
        {
            return None;
        }
        Some(Self {
            case: case.to_owned(),
            position: number,
            operation: operation.to_owned(),
            change,
        })
    }

    pub fn text(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.case,
            self.position,
            self.operation,
            self.change.text()
        )
    }
}

/// The first difference of one case that no exception names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Difference {
    /// The position in the sequence of each version, from one.
    pub before_position: usize,
    pub after_position: usize,
    /// The operation of each entry, or [`RESULT`].
    pub before_operation: &'static str,
    pub after_operation: &'static str,
    pub before: String,
    pub after: String,
    /// The exceptions that would accept this difference.
    pub exceptions: Vec<Exception>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// Every call agrees or has an exception. `calls` counts the first version.
    Agrees {
        calls: usize,
        allowed: usize,
    },
    Differs(Difference),
    /// A run did not finish, so equal calls so far show nothing about the rest.
    Incomplete(String),
}

/// What one version did in one case.
struct Run {
    /// The calls, then the result.
    calls: Vec<EffectCall>,
    incomplete: Option<String>,
}

impl Run {
    fn of(
        program: &ResolvedProgram,
        test: &DeclaredTest,
        steps: CommandSteps,
    ) -> Result<Self, Vec<Diagnostic>> {
        let (run, trace) = interpret_with(program, test, steps, true)?;
        let incomplete = match &run.outcome {
            _ if trace.truncated => Some("made more effect calls than are kept".to_owned()),
            TestOutcome::Returned(_) | TestOutcome::LanguageFailure { .. } => None,
            outcome => Some(outcome.text()),
        };
        let mut calls = trace.calls;
        calls.push(EffectCall {
            operation: RESULT,
            operands: vec![EffectOperand::Bytes(run.outcome.text().into_bytes())],
        });
        Ok(Self { calls, incomplete })
    }

    /// Why nothing can be said about entry `index`: the run stopped before it.
    fn stopped(&self, index: usize) -> Option<&str> {
        self.incomplete
            .as_deref()
            .filter(|_| index + 1 == self.calls.len())
    }
}

/// Run `before` and `after`, one test in two versions of a program, and compare
/// them. Exceptions apply to it under the name `case`. `used` marks each exception that accepted a difference.
pub fn compare(
    case: &str,
    before: (&ResolvedProgram, &DeclaredTest),
    after: (&ResolvedProgram, &DeclaredTest),
    steps: CommandSteps,
    exceptions: &[Exception],
    used: &mut [bool],
) -> Result<Verdict, Vec<Diagnostic>> {
    let before = Run::of(before.0, before.1, steps)?;
    let after = Run::of(after.0, after.1, steps)?;
    Ok(walk(case, &before, &after, exceptions, used))
}

fn walk(
    case: &str,
    before: &Run,
    after: &Run,
    exceptions: &[Exception],
    used: &mut [bool],
) -> Verdict {
    let (mut old, mut new, mut allowed) = (0, 0, 0);
    // Each turn passes an entry, and neither result can be passed alone.
    while let (Some(was), Some(is)) = (before.calls.get(old), after.calls.get(new)) {
        for (version, run, index) in [("first", before, old), ("second", after, new)] {
            if let Some(reason) = run.stopped(index) {
                return Verdict::Incomplete(format!("the {version} version {reason}"));
            }
        }
        if was == is {
            old += 1;
            new += 1;
            continue;
        }
        let exception = |change: Change| {
            let (index, call) = match change {
                Change::Added => (new, is),
                Change::Changed | Change::Removed => (old, was),
            };
            Exception {
                case: case.to_owned(),
                position: index + 1,
                operation: call.operation.to_owned(),
                change,
            }
        };
        let mut possible = Vec::new();
        if was.operation == is.operation {
            possible.push(Change::Changed);
        }
        if was.operation != RESULT {
            possible.push(Change::Removed);
        }
        if is.operation != RESULT {
            possible.push(Change::Added);
        }
        let accepted = possible.iter().find_map(|change| {
            let wanted = exception(*change);
            let index = exceptions.iter().position(|given| *given == wanted)?;
            (!used[index]).then_some((*change, index))
        });
        if let Some((change, index)) = accepted {
            used[index] = true;
            allowed += 1;
            old += usize::from(change != Change::Added);
            new += usize::from(change != Change::Removed);
            continue;
        }
        let (before_text, after_text) = texts(was, is);
        return Verdict::Differs(Difference {
            before_position: old + 1,
            after_position: new + 1,
            before_operation: was.operation,
            after_operation: is.operation,
            before: before_text,
            after: after_text,
            exceptions: likely(&before.calls[old..], &after.calls[new..])
                .into_iter()
                .map(exception)
                .collect(),
        });
    }
    Verdict::Agrees {
        calls: before.calls.len() - 1,
        allowed,
    }
}

/// How the second version most likely got from `old` to `new`, whose first
/// entries differ: the nearer of the two that comes back later was kept.
fn likely(old: &[EffectCall], new: &[EffectCall]) -> Vec<Change> {
    let (was, is) = (&old[0], &new[0]);
    let inserted = new.iter().position(|call| call == was);
    let deleted = old.iter().position(|call| call == is);
    match (inserted, deleted) {
        (Some(inserted), Some(deleted)) if deleted < inserted => vec![Change::Removed],
        (Some(_), _) => vec![Change::Added],
        (None, Some(_)) => vec![Change::Removed],
        (None, None) if was.operation == is.operation => vec![Change::Changed],
        (None, None) if was.operation == RESULT => vec![Change::Added],
        (None, None) if is.operation == RESULT => vec![Change::Removed],
        (None, None) => vec![Change::Removed, Change::Added],
    }
}

fn texts(was: &EffectCall, is: &EffectCall) -> (String, String) {
    let (before, after) = (text(was), text(is));
    if before != after {
        return (before, after);
    }
    // Only the shown part of a long text is equal.
    let byte = was
        .operands
        .iter()
        .zip(&is.operands)
        .find_map(|pair| match pair {
            (EffectOperand::Bytes(old), EffectOperand::Bytes(new)) if old != new => {
                let equal = old.iter().zip(new).take_while(|(a, b)| a == b).count();
                Some(equal + 1)
            }
            _ => None,
        })
        .unwrap_or(1);
    let note = |text: String| format!("{text}, first different at byte {byte}");
    (note(before), note(after))
}

fn text(call: &EffectCall) -> String {
    let operands: Vec<String> = call
        .operands
        .iter()
        .map(|operand| match operand {
            EffectOperand::Number(value) => value.to_string(),
            EffectOperand::Bytes(bytes) if call.operation == RESULT => {
                String::from_utf8_lossy(bytes).into_owned()
            }
            EffectOperand::Bytes(bytes) => shown(bytes),
        })
        .collect();
    if call.operation == RESULT {
        operands.concat()
    } else {
        format!("{}({})", call.operation, operands.join(", "))
    }
}
