//! Graph v87: nested owned storage composed with separate helpers with
//! one direct `byte_get(bytes_as_slice(parameter), index)`.
//!
//! The profile is a closed whole-program allow-list. Selection replaces only
//! the refusal of the frozen nested loan guard, so no older schema moves, and a
//! shape owned by another additive schema cannot be masked by this one.
use super::function_has_nested_storage;
use crate::byte_ops::{ARRAY_AS_SLICE_ID, BYTES_AS_SLICE_ID, COPY_ID, GET_ID, LEN_ID};
use crate::diagnostic::Diagnostic;
use crate::hir::{
    is_scalar_resolved_type, OwnershipMode, ResolvedExpr, ResolvedExprKind as K, ResolvedFunction,
    ResolvedMatchPattern, ResolvedProgram, ResolvedStatement, ResolvedType,
};
use crate::loan_plan::LoanCause;

pub(in crate::graph) const SCHEMA: &str = "semaprax.graph.v87";

/// Select v87 only for the exact complete function set of the current program,
/// after replaying HIR, loans, capacity and cleanup plans independently.
pub(super) fn authenticate(
    program: &ResolvedProgram,
    functions: &[&ResolvedFunction],
) -> Result<bool, Diagnostic> {
    // `requires` refuses instances, so the ordinary functions are complete.
    let complete = functions.len() == program.functions.len()
        && program
            .functions
            .iter()
            .zip(functions)
            .all(|(held, supplied)| std::ptr::eq(held, *supplied));
    if !complete || !requires(program) {
        return Ok(false);
    }
    crate::hir::validate(program)?;
    crate::loan_plan::validate_program(program)?;
    crate::hir::analyze_byte_data_capacity(program)?;
    crate::cleanup_plan::validate_program(program)?;
    Ok(true)
}

/// Structural membership only. It lends no authority: frozen routes use it to
/// refuse, and the current route must also pass [`authenticate`].
pub(in crate::graph) fn requires(program: &ResolvedProgram) -> bool {
    if !program.agents.is_empty()
        || !program.interfaces.is_empty()
        || !program.function_templates.is_empty()
        || !program.function_instances.is_empty()
    {
        return false;
    }
    let mut nested = false;
    let mut read = false;
    for function in &program.functions {
        let Ok(has_nested) = function_has_nested_storage(function) else {
            return false;
        };
        nested |= has_nested;
        if !function.loan_plan.loans.is_empty() {
            if has_nested || !is_direct_reader(function) {
                return false;
            }
            read = true;
        }
    }
    nested
        && read
        && program
            .functions
            .iter()
            .all(|function| function_is_in_profile(program, function))
}

/// The helper owns one `Bytes` parameter beside Copy scalars, returns a Copy
/// scalar, and holds exactly the read call loan and its slice view loan.
fn is_direct_reader(function: &ResolvedFunction) -> bool {
    let [call, loan] = function.loan_plan.loans.as_slice() else {
        return false;
    };
    let mut owners = function
        .params
        .iter()
        .filter(|parameter| !is_scalar_resolved_type(&parameter.ty));
    let (Some(owner), None) = (owners.next(), owners.next()) else {
        return false;
    };
    if owner.ty != ResolvedType::Bytes
        || owner.ownership != OwnershipMode::Own
        || !is_scalar_resolved_type(&function.return_type)
        || !function.requires.is_empty()
        || !function.ensures.is_empty()
        || call.cause != (LoanCause::BorrowedCall { argument: 0 })
        || call.parent.is_some()
        || call.origin != loan.origin
        || loan.cause != LoanCause::SliceView
        || loan.parent.is_some()
        || loan.origin.root != owner.id
        || !loan.origin.projections.is_empty()
    {
        return false;
    }
    let mut reads = 0usize;
    crate::hir::function_value::walk(function, |expression| {
        let K::Call { callee, args, .. } = &expression.kind else {
            return;
        };
        let [view, _] = args.as_slice() else {
            return;
        };
        if callee.as_str() != GET_ID || expression.id != call.site || view.id != loan.site {
            return;
        }
        if let K::BorrowPlace { operation, place } = &view.kind {
            reads += usize::from(
                operation.as_str() == BYTES_AS_SLICE_ID
                    && place.root == owner.id
                    && place.projections.is_empty(),
            );
        }
    });
    reads == 1
}

fn function_is_in_profile(program: &ResolvedProgram, function: &ResolvedFunction) -> bool {
    if !function.effects.is_empty()
        || function.yields.is_some()
        || function.params.iter().any(|parameter| {
            !matches!(
                parameter.ownership,
                OwnershipMode::Value | OwnershipMode::Own
            )
        })
        || function.cleanup.slots.iter().any(|slot| {
            slot.ty != ResolvedType::Bytes
                && !crate::hir::is_flat_owned_byte_record(&program.declarations, &slot.ty)
                && !crate::hir::is_admitted_nested_owned_byte_record(
                    &program.declarations,
                    &slot.ty,
                )
        })
    {
        return false;
    }
    let mut admitted = true;
    crate::hir::function_value::walk(function, |expression| {
        admitted = admitted && expression_is_in_profile(program, expression);
    });
    admitted
}

/// Every unlisted expression or statement belongs to another graph profile.
fn expression_is_in_profile(program: &ResolvedProgram, expression: &ResolvedExpr) -> bool {
    match &expression.kind {
        K::Int(_)
        | K::Int32(_)
        | K::Uint32(_)
        | K::Uint8(_)
        | K::Usize(_)
        | K::Char(_)
        | K::Bool(_)
        | K::ArrayU8(_)
        | K::RepeatArrayU8 { .. }
        | K::Place(_)
        | K::Unary { .. }
        | K::If { .. }
        | K::ConstructRecord { .. } => true,
        K::Binary { left, .. } => is_scalar_resolved_type(&left.ty),
        // An owned `Bytes` view always plans a loan, which `requires` already
        // restricted to the one direct helper read.
        K::BorrowPlace { operation, .. } => {
            matches!(operation.as_str(), ARRAY_AS_SLICE_ID | BYTES_AS_SLICE_ID)
        }
        K::Call {
            callee,
            type_arguments,
            instance,
            ..
        } => {
            type_arguments.is_empty()
                && instance.is_none()
                && (matches!(callee.as_str(), COPY_ID | GET_ID | LEN_ID)
                    || program
                        .functions
                        .iter()
                        .any(|function| function.id == *callee))
        }
        K::LexicalExit { kind, .. } => matches!(kind, crate::ast::LexicalExitKind::Return),
        K::Block { statements, .. } => statements
            .iter()
            .all(|statement| matches!(statement, ResolvedStatement::Let { .. })),
        // Record patterns select the nested destructuring schemas instead.
        K::Match { arms, .. } => arms
            .iter()
            .all(|arm| !matches!(arm.pattern, ResolvedMatchPattern::Record { .. })),
        _ => false,
    }
}
