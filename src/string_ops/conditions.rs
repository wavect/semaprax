//! Allocation-free operands of read-only String operations.
//!
//! HIR keeps the reserved String operation and each operand's ordinary type and
//! mode. This derived set names the operands an operation reads in place: a
//! named whole String owner, a direct field for byte length, or a named `str`
//! view otherwise copied into a String. They create no storage and supply no owned
//! transfer sources. Full HIR validation separately authenticates binding
//! availability and types.
//!
//! The runtime reads the operand after all arguments were evaluated, so an
//! operand is admitted only when no later argument can write, move or end the
//! owner it reads. Everything else keeps its own copy.

use std::collections::BTreeSet;

use crate::hir::{
    ExpressionId, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedType,
};

mod funded;
pub(crate) use funded::function_reads_funded;
pub(crate) use funded::reads_into;

/// Later arguments are inspected up to this many nodes; a larger one keeps the
/// copy. The bound makes the inspection constant work per call.
const LATER_NODES: u32 = 16;

pub(crate) fn is_read_only(op: super::StringOp) -> bool {
    use super::StringOp as S;
    matches!(
        op,
        S::Len
            | S::IsEmpty
            | S::StartsWith
            | S::Contains
            | S::LenChars
            | S::Slice
            | S::Find
            | S::ToI64
            | S::Trim
            | S::ByteAt
            | S::Compare
    )
}

/// The named `str` view behind a conversion that exists only to be read.
pub(crate) fn view_source(argument: &ResolvedExpr) -> Option<&ResolvedExpr> {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &argument.kind
    else {
        return None;
    };
    let [view] = args.as_slice() else {
        return None;
    };
    (callee.as_str() == super::StringOp::FromStr.id()
        && type_arguments.is_empty()
        && view.ty == ResolvedType::Str
        && matches!(&view.kind, ResolvedExprKind::Place(place) if place.projections.is_empty()))
    .then_some(view)
}

/// Whether evaluating `expression` leaves every named owner and view in place.
/// Statements, closures, branches and calls that receive an owner are refused.
fn leaves_owners(expression: &ResolvedExpr, nodes: &mut u32) -> bool {
    let Some(rest) = nodes.checked_sub(1) else {
        return false;
    };
    *nodes = rest;
    match &expression.kind {
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_) => true,
        ResolvedExprKind::Unary { value, .. } => leaves_owners(value, nodes),
        ResolvedExprKind::Binary { left, right, .. } => {
            leaves_owners(left, nodes) && leaves_owners(right, nodes)
        }
        ResolvedExprKind::Call { callee, args, .. } => {
            let reads_only = super::by_id(callee.as_str())
                .is_some_and(|op| op != super::StringOp::Take && !op.reopens_map())
                || crate::str_ops::by_id(callee.as_str()).is_some()
                || args.iter().all(|argument| is_scalar(&argument.ty));
            reads_only && args.iter().all(|argument| leaves_owners(argument, nodes))
        }
        _ => false,
    }
}

fn is_scalar(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::Bool
            | ResolvedType::Char
    )
}

/// The operands one read-only String operation reads in place.
#[derive(Clone, Copy)]
pub(crate) struct Reads<'a> {
    args: &'a [ResolvedExpr],
    mask: u8,
}

impl<'a> Reads<'a> {
    pub(crate) const fn none() -> Self {
        Self { args: &[], mask: 0 }
    }

    pub(crate) fn contains(self, index: usize) -> bool {
        index < 8 && self.mask & (1 << index) != 0
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = &'a ResolvedExpr> {
        self.args
            .iter()
            .enumerate()
            .filter(move |(index, _)| self.contains(*index))
            .map(|(_, argument)| argument)
    }
}

pub(crate) fn operand_reads(op: super::StringOp, args: &[ResolvedExpr]) -> Reads<'_> {
    if !is_read_only(op) || args.len() != op.arity() {
        return Reads::none();
    }
    let mut mask = 0;
    for (index, argument) in args.iter().enumerate() {
        if argument.ty != ResolvedType::String
            || argument.ownership != OwnershipMode::Own
            || op.param_ownership(index) != OwnershipMode::Borrow
        {
            continue;
        }
        // Len consumes the length immediately. There is no second operand
        // that could replace the record between evaluating and reading it.
        let in_place = match &argument.kind {
            ResolvedExprKind::Place(place) => match place.projections.as_slice() {
                [] => true,
                [crate::hir::PlaceProjection::Field(_)] => op == super::StringOp::Len,
                _ => false,
            },
            _ => false,
        };
        if !in_place && view_source(argument).is_none() {
            continue;
        }
        let mut nodes = LATER_NODES;
        if args[index + 1..]
            .iter()
            .all(|later| leaves_owners(later, &mut nodes))
        {
            mask |= 1 << index;
        }
    }
    Reads { args, mask }
}

pub(crate) fn call_reads(expression: &ResolvedExpr) -> Reads<'_> {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &expression.kind
    else {
        return Reads::none();
    };
    match super::by_id(callee.as_str()) {
        Some(op) if type_arguments.is_empty() && expression.ty == op.return_type() => {
            operand_reads(op, args)
        }
        _ => Reads::none(),
    }
}

fn expression_reads(root: &ResolvedExpr) -> BTreeSet<ExpressionId> {
    let mut reads = BTreeSet::new();
    let mut pending = vec![root];
    while let Some(expression) = pending.pop() {
        reads.extend(
            call_reads(expression)
                .iter()
                .map(|argument| argument.id.clone()),
        );
        crate::interpreter::push_trace_child_expressions(expression, &mut pending);
    }
    reads
}

pub(crate) fn function_reads(function: &ResolvedFunction) -> BTreeSet<ExpressionId> {
    expression_reads(&function.body)
}

/// Whether `expression` leaves a value behind that its consumer only reads: a
/// String outside the authenticated allocation-free reads, or a map that is made
/// here. A named map is lent without storage of its own.
fn leaves_temporary(expression: &ResolvedExpr, reads: &BTreeSet<ExpressionId>) -> bool {
    if expression.ty == ResolvedType::String {
        return !reads.contains(&expression.id);
    }
    crate::map_ops::is_collection(&expression.ty)
        && !matches!(expression.kind, ResolvedExprKind::Place(_))
}

/// A condition needs its own lifetime if it creates String or map storage.
/// Independently derived from core HIR.
pub(crate) fn needs_cleanup(condition: &ResolvedExpr) -> bool {
    let reads = expression_reads(condition);
    let mut pending = vec![condition];
    while let Some(expression) = pending.pop() {
        if leaves_temporary(expression, &reads) {
            return true;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

#[cfg(test)]
pub(crate) use funded::work::function_reads_funded_with_work;

/// The most work `call_reads` performs: the operand checks of three arguments
/// and one bounded inspection for each.
#[cfg(test)]
const CALL_READ_UNITS: usize = 8 + 3 * (5 + LATER_NODES as usize);

#[cfg(test)]
pub(crate) fn call_reads_with_work<'a, E>(
    expression: &'a ResolvedExpr,
    work: crate::hir::funded::work::Work<'_, E>,
) -> Result<Reads<'a>, crate::hir::funded::FundedError<E>> {
    use crate::hir::funded::work as paid;
    paid::tick(work, 1)?;
    let ResolvedExprKind::Call { callee, .. } = &expression.kind else {
        return Ok(Reads::none());
    };
    if super::by_id_with_work(callee.as_str(), work)?.is_none() {
        return Ok(Reads::none());
    }
    paid::tick(work, CALL_READ_UNITS)?;
    Ok(call_reads(expression))
}
