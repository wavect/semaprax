//! Admission of one source-declared batch of independent HTTP children.
//!
//! The wrapper is never executed by the batch runner, so it may state nothing
//! beyond its task scope. Each child later runs through the hosted network
//! command, which owns the check of that child's whole call closure and of the
//! module's provider mode. Nothing here grants authority.

use std::collections::BTreeSet;

use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, DeclarationId, IdentityOrigin, OwnershipMode, ResolvedExpr, ResolvedExprKind,
    ResolvedFunction, ResolvedProgram, ResolvedStatement, ResolvedType, ValueId,
};
use crate::network_io_ops::NETWORK_HTTP_EFFECT;
use crate::source_command::RECORDED_HTTPS_EFFECT;

const MAX_CHILDREN: usize = 32;
const SHAPE_HELP: &str = "write `fn batch() -> bool uses { network.http } { tasks { let a = first(); let b = second(); join a } }` with an explicit `@id`, 1 to 32 distinct children and no contracts";
const CHILD_HELP: &str =
    "use children `fn() -> bool uses { network.http }`, each with its own explicit `@id`";
const EFFECT_HELP: &str = "name `network.http` in the module `permit` and in `uses` of the batch and every child; `network.http.recorded` is the only other effect allowed, and the batch and module must carry it when a child does";

/// Return the child identities in source order and the position of the child
/// whose result the scope joins.
pub(super) fn inspect(
    program: &ResolvedProgram,
    id: &str,
) -> Result<(Vec<String>, usize), Vec<Diagnostic>> {
    // The shape below relies on authenticated calls, places and effects.
    hir::validate(program).map_err(|error| vec![error])?;
    let wrapper = find(program, id).ok_or_else(|| {
        vec![Diagnostic::io(
            "SPX-H011",
            format!("I/O batch `{id}` is not an ordinary function"),
        )
        .with_help(SHAPE_HELP)]
    })?;
    if !is_explicit(program, wrapper) {
        return Err(refused(
            format!("I/O batch `{id}` has no explicit stable identity"),
            wrapper.span,
            SHAPE_HELP,
        ));
    }
    if !has_signature(wrapper) || !wrapper.requires.is_empty() || !wrapper.ensures.is_empty() {
        return Err(refused(
            format!("I/O batch `{id}` must be a non-suspending `fn() -> bool` without contracts"),
            wrapper.span,
            SHAPE_HELP,
        ));
    }
    let recorded = http_mode(wrapper).ok_or_else(|| {
        refused(
            format!("I/O batch `{id}` must use `network.http` and no unrelated effect"),
            wrapper.span,
            EFFECT_HELP,
        )
    })?;
    if let Some(effect) = wrapper
        .effects
        .iter()
        .find(|effect| !program.permits.contains(effect))
    {
        return Err(refused(
            format!("I/O batch `{id}` uses `{effect}` outside the module permits"),
            wrapper.span,
            EFFECT_HELP,
        ));
    }
    let (callees, join) = scope(&wrapper.body).ok_or_else(|| {
        refused(
            format!("I/O batch `{id}` must contain only one task scope of 1 to {MAX_CHILDREN} zero-argument calls and a join"),
            wrapper.span,
            SHAPE_HELP,
        )
    })?;

    let mut seen = BTreeSet::from([id]);
    let mut children = Vec::with_capacity(callees.len());
    for (callee, span) in callees {
        let child = callee.as_str();
        if !seen.insert(child) {
            return Err(refused(
                format!("I/O batch `{id}` names `{child}` more than once or calls itself"),
                span,
                CHILD_HELP,
            ));
        }
        let function = find(program, child).ok_or_else(|| {
            refused(
                format!("I/O batch `{id}` child `{child}` is not an ordinary function"),
                span,
                CHILD_HELP,
            )
        })?;
        if !is_explicit(program, function) || !has_signature(function) {
            return Err(refused(
                format!("I/O batch `{id}` child `{child}` needs an explicit identity and a non-suspending `fn() -> bool` signature"),
                span,
                CHILD_HELP,
            ));
        }
        // A wrapper marker needs no copy on the child. The module permits it,
        // and the hosted command applies module markers to every child run.
        if http_mode(function).is_none_or(|marked| marked && !recorded) {
            return Err(refused(
                format!("I/O batch `{id}` child `{child}` must use `network.http`, no unrelated effect and no provider mode that the batch omits"),
                span,
                EFFECT_HELP,
            ));
        }
        children.push(child.to_owned());
    }
    Ok((children, join))
}

fn find<'a>(program: &'a ResolvedProgram, id: &str) -> Option<&'a ResolvedFunction> {
    program
        .functions
        .iter()
        .find(|function| function.id.as_str() == id)
}

fn is_explicit(program: &ResolvedProgram, function: &ResolvedFunction) -> bool {
    program
        .declarations
        .declaration(&function.id)
        .is_some_and(|item| item.identity_origin == IdentityOrigin::Explicit)
}

fn has_signature(function: &ResolvedFunction) -> bool {
    function.params.is_empty()
        && function.return_type == ResolvedType::Bool
        && function.yields.is_none()
}

/// Whether an exact HTTP effect row carries the recorded marker, or `None`
/// when the row lacks the capability or names anything else.
fn http_mode(function: &ResolvedFunction) -> Option<bool> {
    let names = |name: &str| function.effects.iter().any(|effect| effect == name);
    let recorded = names(RECORDED_HTTPS_EFFECT);
    (names(NETWORK_HTTP_EFFECT) && function.effects.len() == 1 + usize::from(recorded))
        .then_some(recorded)
}

/// The callees with their call spans, and the joined position. `None` means
/// that the body holds work which dispatching the children would skip.
fn scope(body: &ResolvedExpr) -> Option<(Vec<(&DeclarationId, Span)>, usize)> {
    let (statements, tail) = task_block(body)?;
    if !(1..=MAX_CHILDREN).contains(&statements.len()) {
        return None;
    }
    let mut callees = Vec::with_capacity(statements.len());
    let mut join = None;
    for (index, statement) in statements.iter().enumerate() {
        let (result, callee, span) = task(statement)?;
        if reads(tail, result) {
            join = Some(index);
        }
        callees.push((callee, span));
    }
    Some((callees, join?))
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

/// One immutable bool task bound to a direct call without arguments. With no
/// arguments, a task cannot depend on a sibling.
fn task(statement: &ResolvedStatement) -> Option<(&ValueId, &DeclarationId, Span)> {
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
    let admitted = type_arguments.is_empty()
        && args.is_empty()
        && binding.ty == ResolvedType::Bool
        && binding.ownership == OwnershipMode::Value
        && is_bool(value);
    admitted.then_some((&binding.id, callee, value.span))
}

fn reads(expression: &ResolvedExpr, source: &ValueId) -> bool {
    is_bool(expression)
        && matches!(&expression.kind, ResolvedExprKind::Place(place)
            if place.root == *source && place.projections.is_empty())
}

fn is_bool(expression: &ResolvedExpr) -> bool {
    expression.ty == ResolvedType::Bool && expression.ownership == OwnershipMode::Value
}

fn refused(message: String, span: Span, help: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::error("SPX-H011", message, span).with_help(help)]
}
