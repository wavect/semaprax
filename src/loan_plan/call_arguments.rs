use super::{record_vec_borrow, OwnershipMode, ResolvedExpr, ResolvedExprKind};

/// A static text literal owns no place: its bytes outlive every call, so a
/// borrowed parameter that receives it opens no loan.
fn is_static_text(argument: &ResolvedExpr) -> bool {
    matches!(argument.kind, ResolvedExprKind::BorrowedUtf8Literal(_))
}

/// Keep `refused` unless `operand` is owned text that a compiler-owned text
/// function or `==` only reads. Such a call leaves the named owner in place, so
/// a live view of that owner is not in conflict. Operands that the function
/// consumes stay refused. Only a refused operand is looked up, once, in the
/// bounded expression list; accepted plans keep their exact work and bytes.
pub(super) fn text_read(
    program: &dyn crate::cleanup::ReplayContext,
    expressions: &[&ResolvedExpr],
    operand: &ResolvedExpr,
    refused: crate::diagnostic::Diagnostic,
) -> Result<(), crate::diagnostic::Diagnostic> {
    let is_operand = |argument: &ResolvedExpr| std::ptr::eq(argument, operand);
    let read = operand.ty == crate::hir::ResolvedType::String
        && expressions.iter().any(|parent| match &parent.kind {
            ResolvedExprKind::Binary {
                op: crate::ast::BinaryOp::Eq | crate::ast::BinaryOp::Ne,
                left,
                right,
            } => is_operand(left) || is_operand(right),
            ResolvedExprKind::Call {
                callee,
                instance: None,
                args,
                ..
            } if program.resolve_call_target(callee, None).is_none() => {
                crate::string_ops::by_id(callee.as_str()).is_some_and(|op| {
                    args.iter().enumerate().any(|(index, argument)| {
                        is_operand(argument) && op.param_ownership(index) == OwnershipMode::Borrow
                    })
                })
            }
            _ => false,
        });
    if read {
        Ok(())
    } else {
        Err(refused)
    }
}

// Native loans use the same exact place origins and CFG interval as ordinary
// borrowed calls. The declared parameter mode is authoritative; a named owned
// argument remains an owned Place node while the invocation borrows it.
pub(super) fn borrowed_call_arguments<'a>(
    program: &dyn crate::cleanup::ReplayContext,
    expression: &'a ResolvedExpr,
) -> Vec<(usize, &'a ResolvedExpr)> {
    match &expression.kind {
        // A Row Loan v1 borrows its whole Vec place exactly like a scoped field
        // read; its enclosing call adds the call-long loan of that same origin.
        ResolvedExprKind::VecFieldRead { args, .. } | ResolvedExprKind::RowLoan { args, .. } => {
            args.first()
                .map(|source| vec![(0, source)])
                .unwrap_or_default()
        }
        ResolvedExprKind::Call {
            callee,
            instance,
            args,
            ..
        } => {
            let target = program.resolve_call_target(callee, instance.as_ref());
            args.iter()
                .enumerate()
                .filter(|(_, argument)| !is_static_text(argument))
                .filter(|(index, argument)| {
                    (crate::vec_ops::string_slot::inspect(expression).is_some() && *index == 0)
                        || crate::vec_ops::field_unique::borrowed_source(expression, *index)
                        || record_vec_borrow::argument(program, expression, *index, argument)
                        || target.map_or_else(
                            || {
                                argument.ownership == OwnershipMode::Borrow
                                    || crate::hir::owned_collection_record::borrowed_vec_argument(
                                        program, expression, *index, argument,
                                    )
                            },
                            |target| {
                                target
                                    .params
                                    .get(*index)
                                    .is_some_and(|p| p.ownership == OwnershipMode::Borrow)
                            },
                        )
                })
                .collect()
        }
        ResolvedExprKind::NativeRustImportCall(call) => {
            let target = program
                .interfaces()
                .iter()
                .flat_map(|i| &i.imports)
                .find(|i| i.id == call.import);
            call.args
                .iter()
                .enumerate()
                .filter(|(_, argument)| !is_static_text(argument))
                .filter(|(index, _)| {
                    target.is_some_and(|i| {
                        i.parameters
                            .get(*index)
                            .is_some_and(|p| p.ownership == OwnershipMode::Borrow)
                    })
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

// Same filters and left-to-right result order, with every actual replacement
// funded before its tuple is appended. The public legacy receiver above is
// retained unchanged for independent callers and saved planner comparison.
pub(super) fn borrowed_call_arguments_paid<'a>(
    program: &dyn crate::cleanup::ReplayContext,
    expression: &'a ResolvedExpr,
    payer: Option<&crate::bounded_output::cfg_reservation::CfgReservation>,
) -> Result<Vec<(usize, &'a ResolvedExpr)>, crate::diagnostic::Diagnostic> {
    let mut out = Vec::new();
    match &expression.kind {
        ResolvedExprKind::VecFieldRead { args, .. } | ResolvedExprKind::RowLoan { args, .. } => {
            if let Some(source) = args.first() {
                super::storage::push(&mut out, (0, source), payer)?;
            }
        }
        ResolvedExprKind::Call {
            callee,
            instance,
            args,
            ..
        } => {
            let target = program.resolve_call_target(callee, instance.as_ref());
            for (index, argument) in args.iter().enumerate() {
                if is_static_text(argument) {
                    continue;
                }
                if (super::paid_predicates::string_slot(expression).is_some() && index == 0)
                    || crate::vec_ops::field_unique::borrowed_source(expression, index)
                    || record_vec_borrow::argument(program, expression, index, argument)
                    || match target {
                        Some(target) => target
                            .params
                            .get(index)
                            .is_some_and(|parameter| parameter.ownership == OwnershipMode::Borrow),
                        None => {
                            argument.ownership == OwnershipMode::Borrow
                                || match payer {
                                    Some(payer) => super::paid_predicates::borrowed_vec_argument(
                                        program, expression, index, argument, payer,
                                    )?,
                                    None => {
                                        crate::hir::owned_collection_record::borrowed_vec_argument(
                                            program, expression, index, argument,
                                        )
                                    }
                                }
                        }
                    }
                {
                    super::storage::push(&mut out, (index, argument), payer)?;
                }
            }
        }
        ResolvedExprKind::NativeRustImportCall(call) => {
            let target = program
                .interfaces()
                .iter()
                .flat_map(|i| &i.imports)
                .find(|i| i.id == call.import);
            for (index, argument) in call.args.iter().enumerate() {
                if is_static_text(argument) {
                    continue;
                }
                if target.is_some_and(|i| {
                    i.parameters
                        .get(index)
                        .is_some_and(|parameter| parameter.ownership == OwnershipMode::Borrow)
                }) {
                    super::storage::push(&mut out, (index, argument), payer)?;
                }
            }
        }
        _ => {}
    }
    Ok(out)
}
