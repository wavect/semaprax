//! Checked pure reducer behind one scoped mailbox worker.
//!
//! Admission selects one explicit Project export of the exact shape
//! `fn(i64, i64) -> i64`, requires its whole dispatch closure to be free of
//! effects and suspensions, and retains the interpreter's dispatch index. One
//! call returns a candidate state or a typed failure; it never publishes state.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::{Failure, Target};
use crate::diagnostic::Diagnostic;
use crate::hir::{OwnershipMode, ResolvedFunction, ResolvedProgram, ResolvedType};
use crate::interpreter::retained_call::{
    evaluate_retained_call, prepare_retained_call, PreparedRetainedCall, RetainedCallOutcome,
    RetainedValue,
};
use crate::project::ProjectRevision;

const SIGNATURE_HELP: &str =
    "export an effect-free `fn update(state: i64, message: i64) -> i64` with an explicit `@id`";

/// One admitted reducer. It borrows the immutable revision and holds no
/// mutable state, so the worker alone owns what a call may change.
pub(super) struct Handler<'a> {
    program: &'a ResolvedProgram,
    prepared: PreparedRetainedCall,
}

impl<'a> Handler<'a> {
    pub(super) fn prepare(
        revision: &'a ProjectRevision,
        id: &str,
        target: Target,
    ) -> Result<Self, Vec<Diagnostic>> {
        let target = match target {
            Target::Interpreter => None,
            Target::Native => Some("native"),
            Target::Web => Some("web"),
        };
        if let Some(target) = target {
            return Err(refused(
                revision,
                id,
                format!("mailbox handler `{id}` cannot run on the {target} target"),
                "select the interpreter target; scoped mailbox workers have no other backend",
            ));
        }
        if !revision
            .manifest()
            .web_exports()
            .iter()
            .any(|export| export == id)
        {
            return Err(refused(
                revision,
                id,
                format!("mailbox handler `{id}` is not an explicit Project export"),
                "add the handler's stable ID to the Project's `[exports] web` list",
            ));
        }
        let program = revision.public_api_program();
        let admitted = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == id)
            .is_some_and(signature_is_admitted);
        if !admitted {
            return Err(refused(
                revision,
                id,
                format!("mailbox handler `{id}` must be a pure `fn(i64, i64) -> i64`"),
                SIGNATURE_HELP,
            ));
        }
        // Explicit identity and body admission, including import refusal, are
        // owned by the retained-call seam and keep its located diagnostics.
        let prepared = prepare_retained_call(program, id)?;
        if !closure_is_pure(program, &prepared) {
            return Err(refused(
                revision,
                id,
                format!("mailbox handler `{id}` reaches a function with effects or suspensions"),
                SIGNATURE_HELP,
            ));
        }
        Ok(Self { program, prepared })
    }

    pub(super) fn id(&self) -> &str {
        self.prepared.function_id()
    }

    /// Compute one candidate state. The caller commits it or discards it.
    pub(super) fn apply(&self, state: i64, message: i64, max_steps: usize) -> Result<i64, Failure> {
        self.apply_on(None, state, message, max_steps)
    }

    pub(super) fn apply_on(
        &self,
        evaluator: Option<&crate::interpreter::retained_call::MailboxEvaluator>,
        state: i64,
        message: i64,
        max_steps: usize,
    ) -> Result<i64, Failure> {
        let arguments = [RetainedValue::I64(state), RetainedValue::I64(message)];
        let evaluation = catch_unwind(AssertUnwindSafe(|| match evaluator {
            Some(thread) => thread.evaluate(self.program, &self.prepared, &arguments, max_steps),
            None => evaluate_retained_call(self.program, &self.prepared, &arguments, max_steps),
        }))
        .map_err(|_| Failure::Panicked)?
        .map_err(|errors| refusal(&errors))?;
        match evaluation.outcome {
            RetainedCallOutcome::Returned(RetainedValue::I64(value)) => Ok(value),
            RetainedCallOutcome::LanguageFailure(status) => Err(Failure::Language(status)),
            RetainedCallOutcome::FuelExhausted => Err(Failure::Steps),
            RetainedCallOutcome::CallDepthExceeded => Err(Failure::Depth),
            RetainedCallOutcome::Returned(_) | RetainedCallOutcome::GuardError(_) => {
                Err(Failure::Rejected)
            }
        }
    }
}

fn signature_is_admitted(function: &ResolvedFunction) -> bool {
    function.effects.is_empty()
        && function.yields.is_none()
        && function.return_type == ResolvedType::I64
        && function.params.len() == 2
        && function.params.iter().all(|parameter| {
            parameter.ownership == OwnershipMode::Value && parameter.ty == ResolvedType::I64
        })
}

/// Every retained identity must resolve to an effect-free function; an
/// identity found in neither inventory fails closed.
fn closure_is_pure(program: &ResolvedProgram, prepared: &PreparedRetainedCall) -> bool {
    prepared.function_ids().all(|id| {
        program
            .functions
            .iter()
            .find(|function| function.id.as_str() == id)
            .or_else(|| {
                program
                    .function_instances
                    .iter()
                    .find(|instance| instance.id.as_str() == id)
                    .map(|instance| &instance.function)
            })
            .is_some_and(|function| function.effects.is_empty() && function.yields.is_none())
    })
}

/// The retained-call worker catches its own panic and reports it only as an
/// `SPX-F105` guard diagnostic, so that text is the one available distinction.
fn refusal(errors: &[Diagnostic]) -> Failure {
    let panicked = errors
        .iter()
        .any(|error| error.code == "SPX-F105" && error.message.contains("thread panicked"));
    if panicked {
        Failure::Panicked
    } else {
        Failure::Rejected
    }
}

/// Place a refusal on the handler's declaration in its own retained source.
/// Linked HIR names no file, so the source is parsed again on this cold path.
fn refused(revision: &ProjectRevision, id: &str, message: String, help: &str) -> Vec<Diagnostic> {
    let place = revision.sources().iter().find_map(|source| {
        let program = crate::parse(source.source(), source.path()).ok()?;
        let function = program
            .functions
            .iter()
            .find(|function| function.stable_id == id)?;
        Some((source.path(), function.span))
    });
    let error = match place {
        Some((path, span)) => Diagnostic::error("SPX-H008", message, span).at_path(path),
        None => Diagnostic::io("SPX-H008", message),
    };
    vec![error.with_help(help)]
}
