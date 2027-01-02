//! Graph v87: nested owned storage composed with separate helpers with
//! one direct `byte_get(bytes_as_slice(parameter), index)`.
//!
//! Graph v88 is the same program whose nested constructors also copy constant
//! in-bounds ranges of named views over local fixed arrays into record leaves.
//! Arrays are Copy storage, so these views own no cleanup and plan no loan;
//! their root and extent are checked here against the authenticated provenance.
//!
//! Graph v89 combines direct readers with a projected slice passed to
//! a mixed task scope. Graph v90 adds a second chain on a sibling field.
//! Graph v91 permits a whole owned record or subtree beside the reader.
//! Graph v92 permits scalar arguments alongside the projected captures and
//! several disjoint owners in one consuming call.
//! The current HIR validator replays disjointness.
//!
//! Each profile is a closed whole-program allow-list. Selection replaces only
//! the refusal of the frozen nested loan guard, so no older schema moves, and a
//! shape owned by another additive schema cannot be masked by this one.
use std::collections::BTreeMap;

use super::function_has_nested_storage;
use crate::byte_ops::{ARRAY_AS_SLICE_ID, BYTES_AS_SLICE_ID, COPY_ID, GET_ID, LEN_ID, RANGE_ID};
use crate::diagnostic::Diagnostic;
use crate::hir::{
    is_scalar_resolved_type, ByteSliceExtent, ByteSliceRootKind, ExpressionId, OwnershipMode,
    ResolvedExpr, ResolvedExprKind as K, ResolvedFunction, ResolvedMatchPattern, ResolvedProgram,
    ResolvedStatement, ResolvedType, ValueId,
};
use crate::loan_plan::LoanCause;
use crate::string_ops::I64_FROM_U8_ID;

pub(in crate::graph) const SCHEMA: &str = "semaprax.graph.v87";
pub(in crate::graph) const RANGED_SCHEMA: &str = "semaprax.graph.v88";

pub(in crate::graph) const PARAMETERIZED_TASK_SCHEMA: &str = "semaprax.graph.v92";
pub(in crate::graph) const TASK_SCHEMA: &str = "semaprax.graph.v89";
pub(in crate::graph) const RECORD_TASK_SCHEMA: &str = "semaprax.graph.v91";
pub(in crate::graph) const SIBLING_SCHEMA: &str = "semaprax.graph.v90";

#[derive(Clone, Copy, Eq, PartialEq)]
enum Profile {
    Tasks {
        siblings: bool,
        record: bool,
        parameterized: bool,
    },
    Direct,
    Ranged,
}

/// Label an already authenticated program. This grants no admission: a program
/// outside these profiles also receives [`SCHEMA`], so callers must first pass
/// [`authenticate`] (or [`requires`] on a refusing route).
pub(super) fn schema(program: &ResolvedProgram) -> &'static str {
    match profile(program) {
        Some(Profile::Tasks {
            parameterized: true,
            ..
        }) => PARAMETERIZED_TASK_SCHEMA,
        Some(Profile::Tasks { record: true, .. }) => RECORD_TASK_SCHEMA,
        Some(Profile::Tasks { siblings: true, .. }) => SIBLING_SCHEMA,
        Some(Profile::Tasks { .. }) => TASK_SCHEMA,
        Some(Profile::Ranged) => RANGED_SCHEMA,
        Some(Profile::Direct) | None => SCHEMA,
    }
}

/// Select v87 through v92 only for the exact complete function set of the current
/// program, after replaying HIR (including byte-view provenance), loans,
/// capacity and cleanup plans independently.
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
    profile(program).is_some()
}

fn profile(program: &ResolvedProgram) -> Option<Profile> {
    if !program.agents.is_empty()
        || !program.interfaces.is_empty()
        || !program.function_templates.is_empty()
        || !program.function_instances.is_empty()
    {
        return None;
    }
    let mut nested = false;
    let mut read = false;
    let mut selected = Profile::Direct;
    for function in &program.functions {
        let has_nested = function_has_nested_storage(function).ok()?;
        nested |= has_nested;
        if !function.loan_plan.loans.is_empty() {
            if has_nested {
                let (siblings, record, parameterized) = projected_task_reader(program, function)?;
                selected = Profile::Tasks {
                    parameterized: parameterized
                        || matches!(
                            selected,
                            Profile::Tasks {
                                parameterized: true,
                                ..
                            }
                        ),
                    siblings: siblings || matches!(selected, Profile::Tasks { siblings: true, .. }),
                    record: record || matches!(selected, Profile::Tasks { record: true, .. }),
                };
                continue;
            }
            if !is_direct_reader(function) {
                return None;
            }
            read = true;
        }
    }
    if !nested || !read {
        return None;
    }
    let tasks = matches!(selected, Profile::Tasks { .. });
    for function in &program.functions {
        if tasks
            && !function.loan_plan.loans.is_empty()
            && function_has_nested_storage(function).ok()?
        {
            continue; // projected_task_reader checked the entire range chain.
        }
        if has_eligible_ranges(program, function)? {
            if tasks {
                return None;
            }
            selected = Profile::Ranged;
        }
    }
    program
        .functions
        .iter()
        .all(|function| function_is_in_profile(program, function, selected))
        .then_some(selected)
}

/// The task reader receives the end of one projected loan chain. A second
/// chain may describe a sibling input that a view helper did not select.
/// Recheck each parent against its own field path, never just the root.
/// Complete HIR and plan replay authenticate endpoints and disjointness.
fn projected_task_reader(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
) -> Option<(bool, bool, bool)> {
    let (call, views) = function.loan_plan.loans.split_last()?;
    let LoanCause::BorrowedCall { argument } = call.cause else {
        return None;
    };
    if views.is_empty() || call.origin.projections.len() < 2 {
        return None;
    }
    let mut tails = BTreeMap::new();
    for view in views {
        if view.cause != LoanCause::SliceView
            || view.origin.root != call.origin.root
            || view.origin.projections.len() < 2
            || tails.insert(&view.origin.projections, view.id) != view.parent
            || tails.len() > 2
        {
            return None;
        }
    }
    if call.parent != Some(*tails.get(&call.origin.projections)?) {
        return None;
    }
    let mut found = false;
    let mut record = false;
    let mut parameterized = false;
    let mut valid = true;
    crate::hir::function_value::walk(function, |expr| match &expr.kind {
        K::Block { statements, .. } => {
            let mut reader = false;
            let mut transfer = false;
            let mut subtree = false;
            let mut has_scalars = false;
            for statement in statements {
                let ResolvedStatement::Let {
                    task: true, value, ..
                } = statement
                else {
                    continue;
                };
                if let K::Call { args, .. } = &value.kind {
                    if value.id == call.site {
                        reader = args.get(usize::from(argument)).is_some_and(|arg| {
                            arg.ownership == OwnershipMode::Borrow
                                && arg.ty == ResolvedType::SliceU8
                        });
                        has_scalars |= args.len() > 1;
                    }
                    for arg in args {
                        if arg.ownership == OwnershipMode::Own {
                            has_scalars |= args.len() > 1;
                            transfer |= arg.ty == ResolvedType::Bytes;
                            subtree |= crate::hir::is_repairable_byte_record(
                                &program.declarations,
                                &arg.ty,
                            );
                        }
                    }
                }
            }
            found |= reader && (transfer || subtree);
            record |= reader && subtree;
            parameterized |= reader && (transfer || subtree) && has_scalars;
        }
        K::ByteRange { .. } => valid &= views.iter().any(|loan| loan.site == expr.id),
        _ => {}
    });
    (valid && found).then_some((tails.len() == 2, record, parameterized))
}

/// `Some(false)` without ranges, `Some(true)` when every range is eligible,
/// and `None` when any range falls outside the v88 shape.
///
/// An eligible range is `bytes_copy(byte_range(view, start, end))` directly
/// initializing a field in a loan-free function returning a nested owned byte
/// record. `view` names `array_as_slice(array)`, `array` is an immutable local
/// initialized by an array literal, and the constant bounds lie inside it.
fn has_eligible_ranges(program: &ResolvedProgram, function: &ResolvedFunction) -> Option<bool> {
    let mut ranges = 0usize;
    let mut copied = Vec::<&ResolvedExpr>::new();
    let mut arrays = BTreeMap::<&ValueId, u32>::new();
    let mut views = BTreeMap::<&ValueId, (&ValueId, &ExpressionId)>::new();
    crate::hir::function_value::walk(function, |expression| match &expression.kind {
        K::ByteRange { .. } => ranges += 1,
        K::ConstructRecord { fields, .. } => {
            copied.extend(fields.iter().filter_map(|field| copied_range(&field.value)));
        }
        K::Block { statements, .. } => {
            for statement in statements {
                let ResolvedStatement::Let {
                    task: false,
                    binding,
                    mutable: false,
                    value,
                    ..
                } = statement
                else {
                    continue;
                };
                match (&binding.ty, &value.kind) {
                    (ResolvedType::ArrayU8(length), K::RepeatArrayU8 { count, .. })
                        if count == length =>
                    {
                        arrays.insert(&binding.id, *length);
                    }
                    (ResolvedType::ArrayU8(length), K::ArrayU8(bytes))
                        if u32::try_from(bytes.len()) == Ok(*length) =>
                    {
                        arrays.insert(&binding.id, *length);
                    }
                    (ResolvedType::SliceU8, K::BorrowPlace { operation, place })
                        if operation.as_str() == ARRAY_AS_SLICE_ID
                            && place.projections.is_empty() =>
                    {
                        views.insert(&binding.id, (&place.root, &value.id));
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    });
    if ranges == 0 {
        return Some(false);
    }
    let eligible = copied.len() == ranges
        && function.loan_plan.loans.is_empty()
        && crate::hir::is_admitted_nested_owned_byte_record(
            &program.declarations,
            &function.return_type,
        )
        && copied
            .iter()
            .all(|range| range_is_array_rooted(program, range, &arrays, &views));
    eligible.then_some(true)
}

/// The range operand of a field initializer that is exactly one range copy.
fn copied_range(value: &ResolvedExpr) -> Option<&ResolvedExpr> {
    let K::Call { callee, args, .. } = &value.kind else {
        return None;
    };
    let [range] = args.as_slice() else {
        return None;
    };
    (callee.as_str() == COPY_ID
        && value.ty == ResolvedType::Bytes
        && matches!(range.kind, K::ByteRange { .. }))
    .then_some(range)
}

fn range_is_array_rooted(
    program: &ResolvedProgram,
    range: &ResolvedExpr,
    arrays: &BTreeMap<&ValueId, u32>,
    views: &BTreeMap<&ValueId, (&ValueId, &ExpressionId)>,
) -> bool {
    let K::ByteRange {
        operation,
        source,
        start,
        end,
    } = &range.kind
    else {
        return false;
    };
    let (K::Place(view), K::Usize(from), K::Usize(to)) = (&source.kind, &start.kind, &end.kind)
    else {
        return false;
    };
    let Some((root, producer)) = views.get(&view.root) else {
        return false;
    };
    let Some(length) = arrays.get(root) else {
        return false;
    };
    let Some(fact) = program.declarations.byte_slice_provenance(&view.root) else {
        return false;
    };
    let extent = ByteSliceExtent::Constant(u64::from(*length));
    operation.as_str() == RANGE_ID
        && range.ty == ResolvedType::SliceU8
        && range.ownership == OwnershipMode::Borrow
        && source.ty == ResolvedType::SliceU8
        && source.ownership == OwnershipMode::Borrow
        && view.projections.is_empty()
        && start.ty == ResolvedType::Usize
        && end.ty == ResolvedType::Usize
        && from <= to
        && *to <= u64::from(*length)
        && fact.vector_field.is_none()
        && fact.root == **root
        && fact.projections.is_empty()
        && fact.projected_type == ResolvedType::ArrayU8(*length)
        && fact.root_kind == ByteSliceRootKind::FixedArray
        && fact.root_length == extent
        && fact.offset == ByteSliceExtent::Constant(0)
        && fact.length == extent
        && fact.producer.as_ref() == Some(*producer)
        && fact.ranges.is_empty()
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

fn function_is_in_profile(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
    selected: Profile,
) -> bool {
    if !function.effects.is_empty()
        || function.yields.is_some()
        || function.params.iter().any(|parameter| {
            !(matches!(
                parameter.ownership,
                OwnershipMode::Value | OwnershipMode::Own
            ) || (matches!(selected, Profile::Tasks { .. })
                && parameter.ownership == OwnershipMode::Borrow
                && parameter.ty == ResolvedType::SliceU8))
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
        admitted = admitted && expression_is_in_profile(program, expression, selected);
    });
    admitted
}

/// Every unlisted expression or statement belongs to another graph profile.
fn expression_is_in_profile(
    program: &ResolvedProgram,
    expression: &ResolvedExpr,
    selected: Profile,
) -> bool {
    match &expression.kind {
        // Only ranges already checked by the selected profile.
        K::ByteRange { .. } => selected != Profile::Direct,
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
                    // The checked-overflow variant widens the byte it read.
                    // v87 keeps refusing this infallible scalar conversion.
                    || (matches!(selected, Profile::Ranged | Profile::Tasks { siblings: true, .. }) && callee.as_str() == I64_FROM_U8_ID)
                    || (matches!(selected, Profile::Tasks { .. }) && callee.as_str() == crate::string_ops::I64_FROM_USIZE_ID)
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
