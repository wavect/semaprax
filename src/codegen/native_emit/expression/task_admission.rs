//! Recheck a resolved task scope before any of its calls may use a worker.
//!
//! The parser's marker is a request, not authority. This check proves from
//! the HIR alone that each task and everything it can call, contracts
//! included, is pure scalar code or a bounded immutable byte read. A refusal is
//! not an error: the caller lowers the same block serially.
#[path = "task_admission/reader.rs"]
mod reader;
#[path = "task_admission/split.rs"]
pub(in crate::codegen::native_emit) mod split;
use super::*;
use crate::hir::ResolvedStatement;
use std::collections::BTreeMap;

const MAX_TASKS: usize = 32;
const MAX_ARGUMENTS: usize = 8;
/// Expressions inspected for one scope, over all reachable functions.
const MAX_NODES: usize = 1 << 16;
/// Calls and loop iterations one task may run. Started siblings drain after a
/// failure, so this also bounds what a failed scope can wait for.
const MAX_STEPS: u64 = 4 * crate::ast::SCOPED_PAIR_MAX_STEPS as u64;
/// Expressions, plus a fixed charge per frame, along the deepest call path.
/// Worker stacks can be much smaller than the entry thread's stack.
const MAX_STACK_WEIGHT: usize = 4096;
const FRAME_WEIGHT: usize = 16;

type Functions<'a> = BTreeMap<&'a DeclarationId, &'a ResolvedFunction>;

#[derive(Clone, Copy)]
struct Cost {
    steps: u64,
    stack: usize,
}

struct Frame<'a> {
    id: &'a DeclarationId,
    /// One entry per call site, so repeated calls are charged repeatedly.
    calls: Vec<&'a ResolvedFunction>,
    next: usize,
    steps: u64,
    own_stack: usize,
    callee_stack: usize,
}

/// Admit the first `scheduled` rows of `block`. The bindings and the join are
/// checked for the complete block. A shorter prefix must hold at least two byte
/// readers and end exactly at a call that takes an owned `Bytes`. That call and
/// every later row stay on the caller, so their bodies are not inspected.
pub(in crate::codegen::native_emit) fn admit(
    program: &hir::ResolvedProgram,
    block: &ResolvedExpr,
    scheduled: usize,
) -> bool {
    let ResolvedExprKind::Block { statements, tail } = &block.kind else {
        return false;
    };
    if !(1..=MAX_TASKS).contains(&statements.len())
        || !(1..=statements.len()).contains(&scheduled)
        || !scalar_value(block)
    {
        return false;
    }
    let mut bindings: Vec<&hir::ResolvedBinding> = Vec::with_capacity(statements.len());
    for statement in statements {
        let ResolvedStatement::Let {
            binding,
            mutable: false,
            task: true,
            ..
        } = statement
        else {
            return false;
        };
        if binding.ownership != hir::OwnershipMode::Value
            || !hir::is_scalar_resolved_type(&binding.ty)
            || bindings.iter().any(|earlier| earlier.id == binding.id)
        {
            return false;
        }
        bindings.push(binding);
    }
    if tail.ty != block.ty
        || !scalar_value(tail)
        || !place_root(tail).is_some_and(|root| {
            bindings
                .iter()
                .any(|binding| binding.id == *root && binding.ty == tail.ty)
        })
    {
        return false;
    }

    let mut functions = Functions::new();
    for function in &program.functions {
        if functions.insert(&function.id, function).is_some() {
            return false;
        }
    }
    let (prefix, rest) = statements.split_at(scheduled);
    if let Some(boundary) = rest.first() {
        let readers = prefix
            .iter()
            .filter(|row| {
                matches!(&row.value().kind, ResolvedExprKind::Call { callee, args, .. }
                    if functions.get(callee).and_then(|f| reader::positions(f))
                        .is_some_and(|(view, _)| args.get(view).is_some_and(|arg| arg.ty == ResolvedType::SliceU8)))
            })
            .count();
        if readers < 2 || !takes_bytes(&functions, boundary.value()) {
            return false;
        }
    }
    let mut proven = BTreeMap::new();
    let mut nodes = MAX_NODES;
    prefix.iter().enumerate().all(|(index, statement)| {
        let value = statement.value();
        // Reader admission is deliberately confined to top-level tasks.
        // A transitive scalar helper may never acquire a borrowed parameter.
        if let ResolvedExprKind::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } = &value.kind
        {
            if let Some(function) = functions.get(callee) {
                if let Some((view_position, seed_position)) = reader::positions(function) {
                    if args.len() != function.params.len() {
                        return false;
                    }
                    let view = &args[view_position];
                    let valid_seed = seed_position.is_none_or(|position| {
                        let seed = &args[position];
                        scalar_value(seed)
                            && seed.ty == ResolvedType::I64
                            && (literal(seed)
                                || place_root(seed).is_some_and(|root| {
                                    bindings
                                        .iter()
                                        .position(|binding| binding.id == *root)
                                        .is_none_or(|source| {
                                            source < index && bindings[source].ty == seed.ty
                                        })
                                }))
                    });
                    return type_arguments.is_empty()
                        && value.ty == bindings[index].ty
                        && scalar_value(value)
                        && value.ty == ResolvedType::I64
                        && view.ty == ResolvedType::SliceU8
                        && view.ownership == hir::OwnershipMode::Borrow
                        && place_root(view).is_some_and(|root| {
                            !bindings.iter().any(|binding| binding.id == *root)
                        })
                        && valid_seed
                        && reader::admit(function, &mut nodes);
                }
            }
        }
        let Some((function, args)) = direct_call(&functions, value) else {
            return false;
        };
        value.ty == bindings[index].ty
            && args.len() <= MAX_ARGUMENTS
            && args.iter().all(|arg| {
                literal(arg)
                    || place_root(arg).is_some_and(|root| {
                        // A root outside this scope is an ordinary captured
                        // scalar. One inside it must already be complete.
                        bindings
                            .iter()
                            .position(|binding| binding.id == *root)
                            .is_none_or(|source| source < index && bindings[source].ty == arg.ty)
                    })
            })
            && bounded_call(&functions, function, &mut proven, &mut nodes)
    })
}

/// A direct call whose one argument moves a `Bytes` owner into the callee.
fn takes_bytes(functions: &Functions<'_>, expr: &ResolvedExpr) -> bool {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &expr.kind
    else {
        return false;
    };
    type_arguments.is_empty()
        && matches!(args.as_slice(), [owner]
            if owner.ty == ResolvedType::Bytes && owner.ownership == hir::OwnershipMode::Own)
        && functions.get(callee).is_some_and(|function| {
            matches!(function.params.as_slice(), [param]
                if param.ty == ResolvedType::Bytes && param.ownership == hir::OwnershipMode::Own)
        })
}

fn scalar_value(expr: &ResolvedExpr) -> bool {
    expr.ownership == hir::OwnershipMode::Value && hir::is_scalar_resolved_type(&expr.ty)
}

fn place_root(expr: &ResolvedExpr) -> Option<&hir::ValueId> {
    match &expr.kind {
        ResolvedExprKind::Place(place) if place.projections.is_empty() => Some(&place.root),
        _ => None,
    }
}

fn literal(expr: &ResolvedExpr) -> bool {
    use ResolvedExprKind as E;
    matches!(
        (&expr.kind, &expr.ty),
        (E::Int(_), ResolvedType::I64)
            | (E::Int32(_), ResolvedType::I32)
            | (E::Char(_), ResolvedType::Char)
            | (E::Uint8(_), ResolvedType::U8)
            | (E::Usize(_), ResolvedType::Usize)
            | (E::Float32(_), ResolvedType::F32)
            | (E::Float64(_), ResolvedType::F64)
            | (E::Bool(_), ResolvedType::Bool)
    )
}

/// An ordinary call of a pure local function whose signature is all scalars.
/// Imports, intrinsics, templates and instances are not in `functions`.
fn direct_call<'a>(
    functions: &Functions<'a>,
    expr: &'a ResolvedExpr,
) -> Option<(&'a ResolvedFunction, &'a [ResolvedExpr])> {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &expr.kind
    else {
        return None;
    };
    let function = functions.get(callee).copied()?;
    (type_arguments.is_empty()
        && scalar_value(expr)
        && function.return_type == expr.ty
        && function.effects.is_empty()
        && function.yields.is_none()
        && function.params.len() == args.len()
        && function.params.iter().zip(args).all(|(param, arg)| {
            param.ownership == hir::OwnershipMode::Value && scalar_value(arg) && param.ty == arg.ty
        }))
    .then_some((function, args.as_slice()))
}

/// Cleanup or loans would need state that a fresh worker context lacks.
fn needs_no_host_state(function: &ResolvedFunction) -> bool {
    let inventory = &function.cleanup;
    let plan = &function.cleanup_plan;
    let loans = &function.loan_plan;
    inventory.slots.is_empty()
        && inventory.flags.is_empty()
        && inventory.entry_state.live_owned_parameters.is_empty()
        && inventory
            .entry_state
            .conditional_owned_parameters
            .is_empty()
        && plan.slots.is_empty()
        && plan.entry_state.live_owned_parameters.is_empty()
        && plan.entry_state.conditional_owned_parameters.is_empty()
        && plan.lexical_control.is_none()
        && loans.loans.is_empty()
        && loans.endpoints.is_empty()
        && loans.edges.is_empty()
}

/// Inspect one function without following its calls.
fn inspect<'a>(
    functions: &Functions<'a>,
    function: &'a ResolvedFunction,
    nodes: &mut usize,
) -> Option<Frame<'a>> {
    use ResolvedExprKind as E;
    use ResolvedStatement as S;
    if !needs_no_host_state(function) || function.body.ty != function.return_type {
        return None;
    }
    // `bounded_fold` authenticates the whole body and both contract lists, so
    // the walk below may then accept that one loop's statements.
    let fold = matches!(function.params.as_slice(), [param]
        if param.ty == ResolvedType::I64
            && param.ownership == hir::OwnershipMode::Value
            && function.return_type == ResolvedType::I64
            && bounded_fold(function, param));
    let mut steps = 1;
    if fold {
        let E::Block { statements, .. } = &function.body.kind else {
            return None;
        };
        let count = statements.iter().find_map(|statement| match statement {
            S::Let { value, .. } => match value.kind {
                E::Int(count) => u64::try_from(count).ok(),
                _ => None,
            },
            _ => None,
        })?;
        steps += count;
    }

    let mut pending: Vec<&'a ResolvedExpr> =
        function.requires.iter().chain(&function.ensures).collect();
    if pending
        .iter()
        .any(|contract| contract.ty != ResolvedType::Bool)
    {
        return None;
    }
    pending.push(&function.body);
    let mut calls = Vec::new();
    let mut own_stack = FRAME_WEIGHT;
    while let Some(expr) = pending.pop() {
        *nodes = nodes.checked_sub(1)?;
        own_stack += 1;
        if own_stack > MAX_STACK_WEIGHT || !scalar_value(expr) {
            return None;
        }
        match &expr.kind {
            E::Unary { value, .. } => pending.push(value),
            E::Binary { left, right, .. } => pending.extend([&**left, &**right]),
            E::If {
                condition,
                then_branch,
                else_branch,
            } => pending.extend([&**condition, &**then_branch, &**else_branch]),
            E::Block { statements, tail } => {
                for statement in statements {
                    match statement {
                        S::Let {
                            mutable: false,
                            task: false,
                            binding,
                            value,
                            ..
                        } if binding.ownership == hir::OwnershipMode::Value
                            && binding.ty == value.ty =>
                        {
                            pending.push(value);
                        }
                        S::Let {
                            task: false, value, ..
                        }
                        | S::Assign { value, .. }
                            if fold =>
                        {
                            pending.push(value);
                        }
                        S::While {
                            condition, body, ..
                        } if fold => pending.extend([&**condition, &**body]),
                        _ => return None,
                    }
                }
                pending.push(tail);
            }
            E::Call { .. } => {
                let (callee, args) = direct_call(functions, expr)?;
                calls.push(callee);
                pending.extend(args);
            }
            _ if literal(expr) || place_root(expr).is_some() => {}
            _ => return None,
        }
    }
    Some(Frame {
        id: &function.id,
        calls,
        next: 0,
        steps,
        own_stack,
        callee_stack: 0,
    })
}

/// Walk the call graph depth first with an explicit stack. `proven` holds
/// `None` while a function is active, so reaching such an entry is recursion.
fn bounded_call<'a>(
    functions: &Functions<'a>,
    root: &'a ResolvedFunction,
    proven: &mut BTreeMap<&'a DeclarationId, Option<Cost>>,
    nodes: &mut usize,
) -> bool {
    if let Some(cost) = proven.get(&root.id) {
        return cost.is_some();
    }
    let Some(frame) = inspect(functions, root, nodes) else {
        return false;
    };
    proven.insert(&root.id, None);
    let mut frames = vec![frame];
    while let Some(frame) = frames.last_mut() {
        if let Some(&callee) = frame.calls.get(frame.next) {
            match proven.get(&callee.id) {
                Some(Some(cost)) => {
                    frame.next += 1;
                    frame.steps = frame.steps.saturating_add(cost.steps);
                    frame.callee_stack = frame.callee_stack.max(cost.stack);
                    if frame.steps > MAX_STEPS {
                        return false;
                    }
                }
                Some(None) => return false,
                None => {
                    // The caller resumes at this same call once it is proven.
                    let Some(next) = inspect(functions, callee, nodes) else {
                        return false;
                    };
                    proven.insert(&callee.id, None);
                    frames.push(next);
                }
            }
            continue;
        }
        let cost = Cost {
            steps: frame.steps,
            stack: frame.own_stack + frame.callee_stack,
        };
        if cost.stack > MAX_STACK_WEIGHT {
            return false;
        }
        proven.insert(frame.id, Some(cost));
        frames.pop();
    }
    true
}
