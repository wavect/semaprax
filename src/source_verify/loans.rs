//! Invocation-local loan bookkeeping: borrow origins, loan activation and
//! release, move marking, and the conditional joins over binding state.

use super::arguments::source_byte_view_place_is_admitted;
use super::binding::{Availability, Binding, BorrowOrigin, SourceLoan, SourceLoanId};
use super::diagnostics::error;
use super::place::{join_definitely_partial, join_moved_places, source_place, SourcePlace};
use super::type_table::TypeTable;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, MatchArm, ParamMode, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use std::collections::HashMap;

pub(super) fn local_borrow_origin(
    program: &dyn ProgramSource,
    expression: &Expr,
    borrower: &str,
    borrower_span: Span,
    variables: &HashMap<String, Binding>,
    types: &TypeTable<'_>,
) -> Option<BorrowOrigin> {
    let (root, projections, parent_loan) = match &expression.kind {
        ExprKind::Var(source) if matches!(variables.get(source)?.ty, Type::SliceU8 | Type::Str) => {
            let parent = variables.get(source)?.borrow_origin.clone();
            parent.map_or_else(
                || Some((source.clone(), Vec::new(), None)),
                |origin| Some((origin.root, origin.projections, Some(origin.loan))),
            )?
        }
        ExprKind::Project { .. } => {
            let (root, value) = super::record_traversal::project(expression, variables, types)?;
            if !matches!(value.ty, Type::Str | Type::SliceU8) {
                return None;
            }
            let ExprKind::Project { base, .. } = &expression.kind else {
                unreachable!()
            };
            let ExprKind::Var(row) = &base.kind else {
                unreachable!()
            };
            let parent = variables.get(row)?.traversal_row.as_deref()?.freeze.clone();
            (root, Vec::new(), Some(parent))
        }
        ExprKind::Call { name, args, .. }
            if program
                .interfaces()
                .iter()
                .flat_map(|interface| &interface.imports)
                .any(|import| {
                    import.name == *name && crate::native_rust_binding::admitted_url_view(import)
                }) =>
        {
            let [source] = args.as_slice() else {
                return None;
            };
            let place = source_place(source, variables, types)?;
            if !place.projections.is_empty() {
                return None;
            }
            let parent = variables.get(&place.root)?.borrow_origin.clone();
            parent.map_or_else(
                || (place.root, Vec::new(), None),
                |origin| (origin.root, origin.projections, Some(origin.loan)),
            )
        }
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if name == "stdin_stream_chunk" && type_arguments.is_empty() => {
            let [source] = args.as_slice() else {
                return None;
            };
            let ExprKind::Var(root) = &source.kind else {
                return None;
            };
            let binding = variables.get(root)?;
            if !crate::stdin_stream_ops::ast_is_reader(&binding.ty) {
                return None;
            }
            (root.clone(), Vec::new(), None)
        }
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if name == crate::vec_ops::string_slot::NAME => {
            let root = super::string_slot::root(type_arguments, args, variables)?;
            (root.to_owned(), Vec::new(), None)
        }
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if name == crate::vec_field::NAME => {
            let (_, result) =
                super::vec_field::signature(types, type_arguments, args, expression.span)?;
            if !matches!(result, Type::Str | Type::SliceU8) {
                return None;
            }
            let place = source_place(args.first()?, variables, types)?;
            (place.root, place.projections, None)
        }
        ExprKind::Call { name, args, .. } => {
            let operation = crate::byte_ops::by_name(name)?;
            if !operation.is_view() && operation != crate::byte_ops::ByteOp::Range {
                return None;
            }
            let source = args.first()?;
            if !source_byte_view_place_is_admitted(operation, source, variables, types)
                && operation != crate::byte_ops::ByteOp::Range
            {
                return None;
            }
            if operation == crate::byte_ops::ByteOp::Range {
                match &source.kind {
                    ExprKind::Var(source) => {
                        let origin = variables.get(source)?.borrow_origin.clone()?;
                        (origin.root, origin.projections, Some(origin.loan))
                    }
                    ExprKind::Call {
                        name,
                        type_arguments,
                        args,
                    } if crate::byte_ops::by_name(name)
                        == Some(crate::byte_ops::ByteOp::BytesAsSlice)
                        && type_arguments.is_empty() =>
                    {
                        let [owner] = args.as_slice() else {
                            return None;
                        };
                        let ExprKind::Var(root) = &owner.kind else {
                            return None;
                        };
                        let binding = variables.get(root)?;
                        if binding.ty != Type::Bytes
                            || binding.mode != ParamMode::Own
                            || binding.availability != Availability::Available
                        {
                            return None;
                        }
                        (root.clone(), Vec::new(), None)
                    }
                    _ => return None,
                }
            } else {
                let place = if operation == crate::byte_ops::ByteOp::StrAsBytes {
                    if let ExprKind::Call { name, args, .. } = &source.kind {
                        if name == crate::vec_field::NAME
                            || name == crate::vec_ops::string_slot::NAME
                        {
                            source_place(args.first()?, variables, types)?
                        } else if crate::byte_ops::by_name(name)
                            == Some(crate::byte_ops::ByteOp::StringAsStr)
                        {
                            let [owner] = args.as_slice() else {
                                return None;
                            };
                            source_place(owner, variables, types)?
                        } else {
                            source_place(source, variables, types)?
                        }
                    } else if let Some((root, _)) =
                        super::record_traversal::project(source, variables, types)
                    {
                        super::place::SourcePlace {
                            root_span: source.span,
                            ty: variables.get(&root)?.ty.clone(),
                            mode: variables.get(&root)?.mode,
                            root,
                            projections: Vec::new(),
                        }
                    } else {
                        source_place(source, variables, types)?
                    }
                } else {
                    source_place(source, variables, types)?
                };
                if place.projections.is_empty() {
                    let parent = variables.get(&place.root)?.borrow_origin.clone();
                    parent.map_or_else(
                        || (place.root, Vec::new(), None),
                        |origin| (origin.root, origin.projections, Some(origin.loan)),
                    )
                } else {
                    (place.root, place.projections, None)
                }
            }
        }
        _ => return None,
    };
    Some(BorrowOrigin {
        root,
        projections,
        loan: SourceLoanId::at(borrower.to_owned(), borrower_span),
        parent: parent_loan,
    })
}

/// The borrower of the loan that a view operand of a comparison holds.
const COMPARED_VIEW: &str = "compared view";

fn is_view(value: Option<&super::binding::CheckedValue>) -> bool {
    value.is_some_and(|value| matches!(value.ty, Type::Str | Type::SliceU8))
}

/// A view that is the left operand of a comparison is read after the right
/// operand has run, so it holds its owner until then, as a view argument holds
/// it for its call: `names[0] == others[take(names)]` compared freed bytes.
pub(super) fn hold_compared_view(
    program: &dyn ProgramSource,
    operand: &Expr,
    value: Option<&super::binding::CheckedValue>,
    variables: &mut HashMap<String, Binding>,
    types: &TypeTable<'_>,
) {
    if !is_view(value) {
        return;
    }
    if let Some(origin) = local_borrow_origin(
        program,
        operand,
        COMPARED_VIEW,
        operand.span,
        variables,
        types,
    ) {
        activate_local_loan(variables, &origin);
    }
}

/// A view argument of a byte operation holds its owner while the arguments
/// after it run, as a view argument of every other call does. The loan is
/// returned for `release_borrowed_bytes_call_loans`.
pub(super) fn hold_argument_view(
    program: &dyn ProgramSource,
    argument: &Expr,
    value: Option<&super::binding::CheckedValue>,
    variables: &mut HashMap<String, Binding>,
    types: &TypeTable<'_>,
) -> Option<(String, SourceLoanId)> {
    if !is_view(value) {
        return None;
    }
    let origin = local_borrow_origin(
        program,
        argument,
        "call view",
        argument.span,
        variables,
        types,
    )?;
    activate_local_loan(variables, &origin);
    Some((origin.root, origin.loan))
}

/// The end of the loan of [`hold_compared_view`], when the comparison is done.
pub(super) fn release_compared_view(
    operand: &Expr,
    value: Option<&super::binding::CheckedValue>,
    variables: &mut HashMap<String, Binding>,
) {
    if !is_view(value) {
        return;
    }
    for binding in variables.values_mut() {
        binding.active_loans.retain(|loan| {
            loan.id.borrower != COMPARED_VIEW
                || loan.id.start != operand.span.start
                || loan.id.end != operand.span.end
        });
    }
}

pub(super) fn activate_local_loan(variables: &mut HashMap<String, Binding>, origin: &BorrowOrigin) {
    if let Some(owner) = variables.get_mut(&origin.root) {
        owner.active_loans.insert(SourceLoan {
            id: origin.loan.clone(),
            projections: origin.projections.clone(),
        });
    }
}

pub(super) fn activate_match_loan(
    variables: &mut HashMap<String, Binding>,
    place: &SourcePlace,
    span: Span,
) {
    if let Some(owner) = variables.get_mut(&place.root) {
        owner.active_loans.insert(SourceLoan {
            id: SourceLoanId::at("match borrow".to_owned(), span),
            projections: place.projections.clone(),
        });
    }
}

/// A loan can protect an ancestor or a descendant of the transferred place.
/// Choose by source location, independent of binding names and insertion order.
pub(super) fn overlapping_loan(
    binding: &Binding,
    projections: &[String],
) -> Option<crate::diagnostic::RelatedLocation> {
    binding
        .active_loans
        .iter()
        .filter(|loan| {
            loan.projections.starts_with(projections) || projections.starts_with(&loan.projections)
        })
        .min_by_key(|loan| (loan.id.start, loan.id.end, &loan.id.borrower))
        .map(|loan| loan.id.location())
}

pub(super) fn expression_uses_name(expression: &Expr, name: &str) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ExprKind::Closure { .. } => {}
            ExprKind::Var(candidate) if candidate == name => return true,
            ExprKind::Call { args, .. } | ExprKind::SuperMethod { args, .. } => {
                pending.extend(args)
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                pending.push(receiver);
                pending.extend(args);
            }
            ExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
            ExprKind::VecConstructor { value, .. }
            | ExprKind::Unary { value, .. }
            | ExprKind::Try { operand: value }
            | ExprKind::Yield { request: value }
            | ExprKind::Project { base: value, .. } => pending.push(value),
            ExprKind::Binary { left, right, .. } => {
                pending.push(left);
                pending.push(right);
            }
            ExprKind::Block { statements, tail } => {
                pending.push(tail);
                for statement in statements {
                    match statement {
                        Statement::Let { value, .. } | Statement::Assign { value, .. } => {
                            pending.push(value)
                        }
                        Statement::Unsafe { body, .. } => pending.push(body),
                        Statement::While {
                            condition, body, ..
                        } => {
                            pending.push(condition);
                            pending.push(body);
                        }
                        Statement::For { values, body, .. }
                        | Statement::ForBorrow { values, body, .. }
                        | Statement::ForOwn { values, body, .. } => {
                            pending.push(values);
                            pending.push(body);
                        }
                    }
                }
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(condition);
                pending.push(then_branch);
                pending.push(else_branch);
            }
            ExprKind::ConstructRecord { fields, .. }
            | ExprKind::ConstructVariant { fields, .. } => {
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                pending.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        pending.push(guard);
                    }
                    pending.push(&arm.value);
                }
            }
            ExprKind::UpdateRecord { base, fields } => {
                pending.push(base);
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::ArrayU8(_)
            | ExprKind::RepeatArrayU8 { .. }
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_)
            | ExprKind::Var(_) => {}
        }
    }
    false
}

pub(super) fn release_dead_local_loans(
    variables: &mut HashMap<String, Binding>,
    remaining: &[Statement],
    tail: &Expr,
) -> usize {
    let dead = variables
        .iter()
        .filter_map(|(name, binding)| {
            let origin = binding.borrow_origin.as_ref()?;
            let used = remaining.iter().any(|statement| match statement {
                Statement::Let { value, .. } | Statement::Assign { value, .. } => {
                    expression_uses_name(value, name)
                }
                Statement::Unsafe { body, .. } => expression_uses_name(body, name),
                Statement::While {
                    condition, body, ..
                } => expression_uses_name(condition, name) || expression_uses_name(body, name),
                Statement::For { values, body, .. }
                | Statement::ForBorrow { values, body, .. }
                | Statement::ForOwn { values, body, .. } => {
                    expression_uses_name(values, name) || expression_uses_name(body, name)
                }
            }) || expression_uses_name(tail, name);
            (!used).then_some((name.clone(), origin.root.clone(), origin.loan.clone()))
        })
        .collect::<Vec<_>>();
    let released = dead.len();
    for (name, root, loan) in dead {
        if let Some(owner) = variables.get_mut(&root) {
            owner.active_loans.retain(|active| active.id != loan);
        }
        if let Some(binding) = variables.get_mut(&name) {
            binding.borrow_origin = None;
        }
    }
    released
}

pub(super) fn mark_value_sources_moved(
    program: &dyn ProgramSource,
    expr: &Expr,
    variables: &mut HashMap<String, Binding>,
    types: &TypeTable<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    enum Frame<'a> {
        Enter(&'a Expr, usize),
        AfterThen {
            else_branch: &'a Expr,
            parent: usize,
            then_scope: usize,
            names: Vec<String>,
        },
        AfterElse {
            parent: usize,
            else_scope: usize,
            names: Vec<String>,
            then_variables: HashMap<String, Binding>,
        },
        AfterMatchArm {
            arms: &'a [MatchArm],
            index: usize,
            parent: usize,
            arm_scope: usize,
            names: Vec<String>,
            joined: Option<HashMap<String, Binding>>,
        },
    }
    let root = std::mem::take(variables);
    let mut scopes = vec![root];
    let mut frames = vec![Frame::Enter(expr, 0)];
    while let Some(frame) = frames.pop() {
        match frame {
            Frame::Enter(expr, scope) => {
                match &expr.kind {
                    ExprKind::Var(name) => {
                        if let Some(binding) = scopes[scope].get_mut(name) {
                            if types.needs_drop(&binding.ty)
                                && binding.mode == ParamMode::Own
                                && binding.availability == Availability::Available
                            {
                                if let Some(location) = overlapping_loan(binding, &[]) {
                                    diagnostics.push(error(
                                    program,
                                    "SPX-T265",
                                    "move or transfer would invalidate an active shared loan",
                                    expr.span,
                                ).with_related(location));
                                } else {
                                    binding.availability = Availability::Moved;
                                }
                            }
                        }
                    }
                    ExprKind::Block { tail, .. } => frames.push(Frame::Enter(tail, scope)),
                    ExprKind::Project { base, .. } => {
                        if let Some(place) = source_place(expr, &scopes[scope], types) {
                            if let Some(binding) = scopes[scope].get_mut(&place.root) {
                                if binding.mode == ParamMode::Own {
                                    if let Some(location) =
                                        overlapping_loan(binding, &place.projections)
                                    {
                                        diagnostics.push(error(
                                        program,
                                        "SPX-T265",
                                        "move or transfer would invalidate an active shared loan",
                                        expr.span,
                                    ).with_related(location));
                                    } else {
                                        binding
                                            .moved_places
                                            .insert(place.projections, Availability::Moved);
                                    }
                                }
                            }
                        } else {
                            frames.push(Frame::Enter(base, scope));
                        }
                    }
                    ExprKind::If {
                        then_branch,
                        else_branch,
                        ..
                    } => {
                        let names = scopes[scope].keys().cloned().collect::<Vec<_>>();
                        let then_scope = scopes.len();
                        scopes.push(scopes[scope].clone());
                        frames.push(Frame::AfterThen {
                            else_branch,
                            parent: scope,
                            then_scope,
                            names,
                        });
                        frames.push(Frame::Enter(then_branch, then_scope));
                    }
                    ExprKind::Match { arms, .. } => {
                        if let Some(first) = arms.first() {
                            let names = scopes[scope].keys().cloned().collect::<Vec<_>>();
                            let arm_scope = scopes.len();
                            scopes.push(scopes[scope].clone());
                            frames.push(Frame::AfterMatchArm {
                                arms,
                                index: 0,
                                parent: scope,
                                arm_scope,
                                names,
                                joined: None,
                            });
                            frames.push(Frame::Enter(&first.value, arm_scope));
                        }
                    }
                    ExprKind::UpdateRecord { .. } | ExprKind::ConstructRecord { .. } => {}
                    _ => {}
                }
            }
            Frame::AfterThen {
                else_branch,
                parent,
                then_scope,
                names,
            } => {
                debug_assert_eq!(then_scope + 1, scopes.len());
                let then_variables = scopes.pop().expect("then move scope is active");
                let else_scope = scopes.len();
                scopes.push(scopes[parent].clone());
                frames.push(Frame::AfterElse {
                    parent,
                    else_scope,
                    names,
                    then_variables,
                });
                frames.push(Frame::Enter(else_branch, else_scope));
            }
            Frame::AfterElse {
                parent,
                else_scope,
                names,
                then_variables,
            } => {
                debug_assert_eq!(else_scope + 1, scopes.len());
                let else_variables = scopes.pop().expect("else move scope is active");
                for name in names {
                    if let Some(binding) = scopes[parent].get_mut(&name) {
                        let then_state = then_variables
                            .get(&name)
                            .map_or(Availability::Available, |value| value.availability);
                        let else_state = else_variables
                            .get(&name)
                            .map_or(Availability::Available, |value| value.availability);
                        binding.availability = then_state.join(else_state);
                        if let (Some(then_binding), Some(else_binding)) =
                            (then_variables.get(&name), else_variables.get(&name))
                        {
                            binding.moved_places = join_moved_places(then_binding, else_binding);
                            binding.definitely_partial =
                                join_definitely_partial(then_binding, else_binding);
                        }
                    }
                }
            }
            Frame::AfterMatchArm {
                arms,
                index,
                parent,
                arm_scope,
                names,
                mut joined,
            } => {
                debug_assert_eq!(arm_scope + 1, scopes.len());
                let completed = scopes.pop().expect("active match move scope retained");
                if let Some(current) = joined.as_mut() {
                    join_conditional(current, &completed, &names);
                } else {
                    joined = Some(completed);
                }
                let next = index + 1;
                if let Some(arm) = arms.get(next) {
                    let arm_scope = scopes.len();
                    scopes.push(scopes[parent].clone());
                    frames.push(Frame::AfterMatchArm {
                        arms,
                        index: next,
                        parent,
                        arm_scope,
                        names,
                        joined,
                    });
                    frames.push(Frame::Enter(&arm.value, arm_scope));
                } else if let Some(joined) = joined {
                    merge_moved(&mut scopes[parent], &joined, &names);
                }
            }
        }
    }
    *variables = scopes.pop().expect("root move scope is retained");
}

pub(super) fn merge_moved(
    target: &mut HashMap<String, Binding>,
    source: &HashMap<String, Binding>,
    names: &[String],
) {
    for name in names {
        if let (Some(target), Some(source)) = (target.get_mut(name), source.get(name)) {
            target.availability = source.availability;
            target.moved_places.clone_from(&source.moved_places);
            target
                .definitely_partial
                .clone_from(&source.definitely_partial);
        }
    }
}

pub(super) fn join_conditional(
    baseline: &mut HashMap<String, Binding>,
    conditional: &HashMap<String, Binding>,
    names: &[String],
) {
    for name in names {
        if let (Some(baseline), Some(conditional)) = (baseline.get_mut(name), conditional.get(name))
        {
            let moved_places = join_moved_places(baseline, conditional);
            let definitely_partial = join_definitely_partial(baseline, conditional);
            baseline.availability = baseline.availability.join(conditional.availability);
            baseline
                .active_loans
                .extend(conditional.active_loans.iter().cloned());
            baseline.moved_places = moved_places;
            baseline.definitely_partial = definitely_partial;
        }
    }
}
