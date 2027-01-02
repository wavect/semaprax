//! Recheck the one recursive task scope that may use the split pool.
//!
//! Ordinary admission refuses every cycle. This check admits a single one: a
//! function of a depth and a seed whose only self calls are the first two tasks
//! of this scope, each one level down. Its checked precondition bounds the
//! depth, so the tree is finite before any of it runs. As in the parent
//! module, only the HIR counts and a refusal means serial lowering.
use super::*;
use crate::ast::BinaryOp;

/// Matches the largest `SPX_SPLIT_CUTOFF`, which makes every tree serial.
const MAX_DEPTH: i64 = 12;
/// Calls and loop iterations of one tree node, without its two subtrees. A
/// tree has at most `2^(MAX_DEPTH + 1) - 1` nodes, which bounds the total.
const MAX_NODE_STEPS: u64 = crate::ast::SCOPED_PAIR_MAX_STEPS as u64;
/// The function itself, its thunk and the two runtime frames between levels.
const LEVEL_WEIGHT: usize = 4 * FRAME_WEIGHT;

struct Split<'a> {
    function: &'a ResolvedFunction,
    scope: &'a ResolvedExpr,
    combine: &'a ResolvedFunction,
    /// Largest depth that the precondition lets through.
    depth: usize,
    /// Expressions inside `scope`.
    nodes: usize,
}

pub(in crate::codegen::native_emit) fn admit(
    program: &hir::ResolvedProgram,
    block: &ResolvedExpr,
) -> bool {
    let mut functions = Functions::new();
    for function in &program.functions {
        if functions.insert(&function.id, function).is_some() {
            return false;
        }
    }
    // This must be the exact block in the enclosing function.
    program
        .functions
        .iter()
        .filter_map(|function| recognize(&functions, function))
        .find(|split| std::ptr::eq(split.scope, block))
        .is_some_and(|split| bounded(&functions, &split))
}

/// Match the exact shape of the function. The purity and the cost of whatever
/// it evaluates are left to `bounded`.
fn recognize<'a>(functions: &Functions<'a>, function: &'a ResolvedFunction) -> Option<Split<'a>> {
    use ResolvedExprKind as E;
    let [depth, seed] = function.params.as_slice() else {
        return None;
    };
    if [depth, seed]
        .iter()
        .any(|param| param.ty != ResolvedType::I64 || param.ownership != hir::OwnershipMode::Value)
        || function.return_type != ResolvedType::I64
        || function.body.ty != ResolvedType::I64
    {
        return None;
    }
    let bound = depth_bound(function, &depth.id)?;

    let E::Block { statements, tail } = &function.body.kind else {
        return None;
    };
    // `decreases depth` is a hidden binding in front of the written body.
    match statements.as_slice() {
        [] => {}
        [measure] if place_root(local(measure)?.1) == Some(&depth.id) => {}
        _ => return None,
    }
    let E::If {
        condition,
        else_branch,
        ..
    } = &plain(tail).kind
    else {
        return None;
    };
    if compared(condition, BinaryOp::Eq, &depth.id) != Some(0) {
        return None;
    }
    let E::Block { statements, tail } = &plain(else_branch).kind else {
        return None;
    };
    let smaller = statements.iter().find_map(|statement| {
        let (binding, value) = local(statement)?;
        (compared(value, BinaryOp::Sub, &depth.id) == Some(1)).then_some(&binding.id)
    })?;

    let scope = plain(tail);
    let (combine, nodes) = tasks(functions, function, smaller, scope)?;
    Some(Split {
        function,
        scope,
        combine,
        depth: bound,
        nodes,
    })
}

/// The `n` of `depth <= n`, given that the precondition also has `depth >= 0`.
/// Every call checks its precondition before its body, so both hold at a split.
fn depth_bound(function: &ResolvedFunction, depth: &hir::ValueId) -> Option<usize> {
    let mut pending: Vec<&ResolvedExpr> = function.requires.iter().collect();
    let mut nonnegative = false;
    let mut bound: Option<i64> = None;
    while let Some(clause) = pending.pop() {
        if let ResolvedExprKind::Binary {
            op: BinaryOp::And,
            left,
            right,
        } = &clause.kind
        {
            pending.extend([&**left, &**right]);
        } else if compared(clause, BinaryOp::Ge, depth) == Some(0) {
            nonnegative = true;
        } else if let Some(limit) = compared(clause, BinaryOp::Le, depth) {
            bound = Some(bound.map_or(limit, |known| known.min(limit)));
        }
    }
    bound
        .filter(|limit| nonnegative && (0..=MAX_DEPTH).contains(limit))
        .and_then(|limit| usize::try_from(limit).ok())
}

/// Two self calls one level down that do not read each other, then a call of
/// another function whose result the scope returns.
fn tasks<'a>(
    functions: &Functions<'a>,
    function: &'a ResolvedFunction,
    smaller: &hir::ValueId,
    scope: &'a ResolvedExpr,
) -> Option<(&'a ResolvedFunction, usize)> {
    let ResolvedExprKind::Block { statements, tail } = &scope.kind else {
        return None;
    };
    let [left, right, last] = statements.as_slice() else {
        return None;
    };
    let tasks = [task(left)?, task(right)?, task(last)?];
    let position = |id: &hir::ValueId| tasks.iter().position(|(binding, _)| binding.id == *id);
    // A repeated or captured identity would resolve to an earlier position.
    if tasks
        .iter()
        .enumerate()
        .any(|(index, (binding, _))| position(&binding.id) != Some(index))
        || position(smaller).is_some()
        || scope.ty != ResolvedType::I64
        || tail.ty != ResolvedType::I64
        || place_root(tail).and_then(position) != Some(2)
    {
        return None;
    }
    // An argument is a literal, a captured scalar or one of `ready` results.
    let available = |argument: &ResolvedExpr, ready: usize| {
        literal(argument)
            || place_root(argument)
                .is_some_and(|root| position(root).is_none_or(|source| source < ready))
    };
    for (_, value) in &tasks[..2] {
        let (target, args) = direct_call(functions, value)?;
        let [depth, seed] = args else {
            return None;
        };
        if target.id != function.id || place_root(depth) != Some(smaller) || !available(seed, 0) {
            return None;
        }
    }
    let (combine, args) = direct_call(functions, tasks[2].1)?;
    if combine.id == function.id
        || args.len() > MAX_ARGUMENTS
        || !args.iter().all(|argument| available(argument, 2))
    {
        return None;
    }
    // Three calls, two pairs of arguments and the joined read.
    Some((combine, 8 + args.len()))
}

/// Walk everything one call evaluates except its two subtrees, contracts
/// included. Both branches are charged to every node, which overestimates.
fn bounded<'a>(functions: &Functions<'a>, split: &Split<'a>) -> bool {
    use ResolvedExprKind as E;
    let function = split.function;
    if !needs_no_host_state(function) {
        return false;
    }
    let mut pending: Vec<&'a ResolvedExpr> =
        function.requires.iter().chain(&function.ensures).collect();
    if pending
        .iter()
        .any(|contract| contract.ty != ResolvedType::Bool)
    {
        return false;
    }
    pending.push(&function.body);

    let mut proven: BTreeMap<&'a DeclarationId, Option<Cost>> = BTreeMap::new();
    // `None` marks an active function. Any other way back here is refused.
    proven.insert(&function.id, None);
    let mut nodes = MAX_NODES;
    let mut steps = 1u64;
    let mut own_stack = LEVEL_WEIGHT + split.nodes;
    let mut callee_stack = 0;
    while let Some(expr) = pending.pop() {
        let Some(remaining) = nodes.checked_sub(1) else {
            return false;
        };
        nodes = remaining;
        own_stack += 1;
        if own_stack > MAX_STACK_WEIGHT || !scalar_value(expr) {
            return false;
        }
        let callee = if std::ptr::eq(expr, split.scope) {
            // `tasks` has already checked the contents of the scope.
            split.combine
        } else {
            match &expr.kind {
                E::Unary { value, .. } => {
                    pending.push(value);
                    continue;
                }
                E::Binary { left, right, .. } => {
                    pending.extend([&**left, &**right]);
                    continue;
                }
                E::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    pending.extend([&**condition, &**then_branch, &**else_branch]);
                    continue;
                }
                E::Block { statements, tail } => {
                    for statement in statements {
                        let Some((_, value)) = local(statement) else {
                            return false;
                        };
                        pending.push(value);
                    }
                    pending.push(tail);
                    continue;
                }
                E::Call { .. } => {
                    let Some((callee, args)) = direct_call(functions, expr) else {
                        return false;
                    };
                    pending.extend(args);
                    callee
                }
                _ if literal(expr) || place_root(expr).is_some() => continue,
                _ => return false,
            }
        };
        if !bounded_call(functions, callee, &mut proven, &mut nodes) {
            return false;
        }
        let Some(Some(cost)) = proven.get(&callee.id).copied() else {
            return false;
        };
        steps = steps.saturating_add(cost.steps);
        callee_stack = callee_stack.max(cost.stack);
        if steps > MAX_NODE_STEPS {
            return false;
        }
    }
    // A leaf has depth zero, so the deepest path has one more frame than that.
    (split.depth + 1) * own_stack + callee_stack <= MAX_STACK_WEIGHT
}

/// An immutable by-value binding outside any task scope.
fn local(statement: &ResolvedStatement) -> Option<(&hir::ResolvedBinding, &ResolvedExpr)> {
    match statement {
        ResolvedStatement::Let {
            task: false,
            mutable: false,
            binding,
            value,
            ..
        } if binding.ownership == hir::OwnershipMode::Value && binding.ty == value.ty => {
            Some((binding, value))
        }
        _ => None,
    }
}

fn task(statement: &ResolvedStatement) -> Option<(&hir::ResolvedBinding, &ResolvedExpr)> {
    match statement {
        ResolvedStatement::Let {
            task: true,
            mutable: false,
            binding,
            value,
            ..
        } if binding.ownership == hir::OwnershipMode::Value
            && binding.ty == ResolvedType::I64
            && value.ty == ResolvedType::I64 =>
        {
            Some((binding, value))
        }
        _ => None,
    }
}

/// Strip the blocks that only group an expression.
fn plain(mut expr: &ResolvedExpr) -> &ResolvedExpr {
    while let ResolvedExprKind::Block { statements, tail } = &expr.kind {
        if !statements.is_empty() {
            break;
        }
        expr = tail;
    }
    expr
}

/// The `n` of `value <op> n` for one exact operator and variable.
fn compared(expr: &ResolvedExpr, op: BinaryOp, value: &hir::ValueId) -> Option<i64> {
    match &expr.kind {
        ResolvedExprKind::Binary {
            op: found,
            left,
            right,
        } if *found == op && place_root(left) == Some(value) => match right.kind {
            ResolvedExprKind::Int(n) if right.ty == ResolvedType::I64 => Some(n),
            _ => None,
        },
        _ => None,
    }
}
