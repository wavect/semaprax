//! Checked pure stages behind one scoped pipeline.
//!
//! Admission selects one explicit `fn(own Bytes) -> i64` whose whole body is a
//! three-task chain: produce, transform, consume. The wrapper may state nothing
//! else, because a pipeline dispatches the three callees separately and never
//! runs the wrapper itself. Every stage is an interpreter call of its checked
//! function, including that function's contracts and cleanup.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::Failure;
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, DeclarationId, IdentityOrigin, OwnershipMode, ResolvedExpr, ResolvedExprKind,
    ResolvedFunction, ResolvedProgram, ResolvedStatement, ResolvedType, ValueId,
};
use crate::interpreter::retained_call::{
    evaluate_retained_call, prepare_retained_call, PreparedRetainedCall, RetainedCallOutcome,
    RetainedValue,
};

const SHAPE_HELP: &str = "write `fn process(input: own Bytes) -> i64 { tasks { let a = produce(input); let b = transform(a); let c = consume(b); join c } }` with an explicit `@id` and no contracts or effects";
const STAGE_HELP: &str = "use effect-free stages `fn(own Bytes) -> Bytes`, `fn(own Bytes) -> Bytes` and `fn(own Bytes) -> i64`";

/// The three admitted calls. They borrow the immutable program and hold no
/// mutable state, so concurrent workers can share one value.
pub(super) struct Stages<'a> {
    program: &'a ResolvedProgram,
    produce: PreparedRetainedCall,
    transform: PreparedRetainedCall,
    consume: PreparedRetainedCall,
}

impl<'a> Stages<'a> {
    pub(super) fn prepare(program: &'a ResolvedProgram, id: &str) -> Result<Self, Vec<Diagnostic>> {
        // Shape inspection below relies on authenticated places and ownership.
        hir::validate(program).map_err(|error| vec![error])?;
        let wrapper = find(program, id).ok_or_else(|| {
            vec![
                Diagnostic::io("SPX-H009", format!("pipeline `{id}` is not a function"))
                    .with_help(SHAPE_HELP),
            ]
        })?;
        let explicit = program
            .declarations
            .declaration(&wrapper.id)
            .is_some_and(|item| item.identity_origin == IdentityOrigin::Explicit);
        if !explicit {
            return Err(refused(
                format!("pipeline `{id}` has no explicit stable identity"),
                wrapper.span,
                SHAPE_HELP,
            ));
        }
        let [produce, transform, consume] = chain(wrapper).ok_or_else(|| {
            refused(
                format!("pipeline `{id}` must contain only one linear three-task chain over its owned input"),
                wrapper.span,
                SHAPE_HELP,
            )
        })?;
        Ok(Self {
            program,
            produce: stage(program, id, produce, &ResolvedType::Bytes)?,
            transform: stage(program, id, transform, &ResolvedType::Bytes)?,
            consume: stage(program, id, consume, &ResolvedType::I64)?,
        })
    }

    pub(super) fn produce(&self, input: Vec<u8>, max_steps: usize) -> Result<Vec<u8>, Failure> {
        bytes(self.call(&self.produce, input, max_steps)?)
    }

    pub(super) fn transform(&self, input: Vec<u8>, max_steps: usize) -> Result<Vec<u8>, Failure> {
        bytes(self.call(&self.transform, input, max_steps)?)
    }

    pub(super) fn consume(&self, input: Vec<u8>, max_steps: usize) -> Result<i64, Failure> {
        match self.call(&self.consume, input, max_steps)? {
            RetainedValue::I64(value) => Ok(value),
            _ => Err(Failure::Rejected),
        }
    }

    /// Consume one payload. On failure nothing is returned to retry with.
    fn call(
        &self,
        prepared: &PreparedRetainedCall,
        input: Vec<u8>,
        max_steps: usize,
    ) -> Result<RetainedValue, Failure> {
        let arguments = [RetainedValue::Bytes(input)];
        let evaluation = catch_unwind(AssertUnwindSafe(|| {
            evaluate_retained_call(self.program, prepared, &arguments, max_steps)
        }))
        .map_err(|_| Failure::Panicked)?
        .map_err(|errors| refusal(&errors))?;
        match evaluation.outcome {
            RetainedCallOutcome::Returned(value) => Ok(value),
            RetainedCallOutcome::LanguageFailure(status) => Err(Failure::Language(status)),
            RetainedCallOutcome::FuelExhausted => Err(Failure::Steps),
            RetainedCallOutcome::CallDepthExceeded => Err(Failure::Depth),
            RetainedCallOutcome::GuardError(_) => Err(Failure::Rejected),
        }
    }
}

fn bytes(value: RetainedValue) -> Result<Vec<u8>, Failure> {
    match value {
        RetainedValue::Bytes(value) => Ok(value),
        _ => Err(Failure::Rejected),
    }
}

fn find<'a>(program: &'a ResolvedProgram, id: &str) -> Option<&'a ResolvedFunction> {
    program
        .functions
        .iter()
        .find(|function| function.id.as_str() == id)
}

/// Return the callees in dependency order, or `None` if the wrapper has any
/// other statement, dependency, result or obligation that stages would skip.
fn chain(wrapper: &ResolvedFunction) -> Option<[&DeclarationId; 3]> {
    if !signature_is_admitted(wrapper, &ResolvedType::I64)
        || !wrapper.requires.is_empty()
        || !wrapper.ensures.is_empty()
    {
        return None;
    }
    let (statements, tail) = task_block(&wrapper.body)?;
    let [first, second, third] = statements else {
        return None;
    };
    let input = &wrapper.params.first()?.id;
    let (produced, produce) = link(first, input, &ResolvedType::Bytes)?;
    let (transformed, transform) = link(second, produced, &ResolvedType::Bytes)?;
    let (consumed, consume) = link(third, transformed, &ResolvedType::I64)?;
    reads(tail, consumed, &ResolvedType::I64).then_some([produce, transform, consume])
}

/// The scope is either the function block itself or that block's only content.
fn task_block(body: &ResolvedExpr) -> Option<(&[ResolvedStatement], &ResolvedExpr)> {
    let ResolvedExprKind::Block { statements, tail } = &body.kind else {
        return None;
    };
    if !statements.is_empty() {
        return Some((statements.as_slice(), tail.as_ref()));
    }
    let ResolvedExprKind::Block { statements, tail } = &tail.kind else {
        return None;
    };
    Some((statements.as_slice(), tail.as_ref()))
}

/// One immutable task binding that passes exactly `source` to a direct call.
fn link<'a>(
    statement: &'a ResolvedStatement,
    source: &ValueId,
    result: &ResolvedType,
) -> Option<(&'a ValueId, &'a DeclarationId)> {
    let ResolvedStatement::Let {
        task: true,
        mutable: false,
        binding,
        value,
        ..
    } = statement
    else {
        return None;
    };
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &value.kind
    else {
        return None;
    };
    let [argument] = args.as_slice() else {
        return None;
    };
    let admitted = type_arguments.is_empty()
        && binding.ty == *result
        && binding.ownership == mode(result)
        && value.ty == *result
        && value.ownership == mode(result)
        && reads(argument, source, &ResolvedType::Bytes);
    admitted.then_some((&binding.id, callee))
}

/// A whole-value read of `source`. `Bytes` must move, never lend or alias.
fn reads(expression: &ResolvedExpr, source: &ValueId, ty: &ResolvedType) -> bool {
    expression.ty == *ty
        && expression.ownership == mode(ty)
        && matches!(&expression.kind, ResolvedExprKind::Place(place)
            if place.root == *source && place.projections.is_empty())
}

fn mode(ty: &ResolvedType) -> OwnershipMode {
    if *ty == ResolvedType::Bytes {
        OwnershipMode::Own
    } else {
        OwnershipMode::Value
    }
}

fn signature_is_admitted(function: &ResolvedFunction, result: &ResolvedType) -> bool {
    is_pure(function)
        && function.return_type == *result
        && matches!(function.params.as_slice(), [parameter]
            if parameter.ownership == OwnershipMode::Own && parameter.ty == ResolvedType::Bytes)
}

fn is_pure(function: &ResolvedFunction) -> bool {
    function.effects.is_empty() && function.yields.is_none()
}

fn stage(
    program: &ResolvedProgram,
    pipeline: &str,
    id: &DeclarationId,
    result: &ResolvedType,
) -> Result<PreparedRetainedCall, Vec<Diagnostic>> {
    let function = find(program, id.as_str()).ok_or_else(|| {
        vec![Diagnostic::io(
            "SPX-H009",
            format!("pipeline `{pipeline}` stage `{id}` is not an ordinary function"),
        )
        .with_help(STAGE_HELP)]
    })?;
    if !signature_is_admitted(function, result) {
        return Err(refused(
            format!("pipeline `{pipeline}` stage `{id}` has an unsupported signature or effect"),
            function.span,
            STAGE_HELP,
        ));
    }
    // Explicit stage identity and body admission, including import refusal,
    // are owned by the retained-call seam and keep its located diagnostics.
    let prepared = prepare_retained_call(program, id.as_str())?;
    if !closure_is_pure(program, &prepared) {
        return Err(refused(
            format!("pipeline `{pipeline}` stage `{id}` reaches an effect or suspension"),
            function.span,
            STAGE_HELP,
        ));
    }
    Ok(prepared)
}

/// An identity found in neither function inventory fails closed.
fn closure_is_pure(program: &ResolvedProgram, prepared: &PreparedRetainedCall) -> bool {
    prepared.function_ids().all(|id| {
        find(program, id)
            .or_else(|| {
                program
                    .function_instances
                    .iter()
                    .find(|instance| instance.id.as_str() == id)
                    .map(|instance| &instance.function)
            })
            .is_some_and(is_pure)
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

fn refused(message: String, span: Span, help: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::error("SPX-H009", message, span).with_help(help)]
}
