//! Argument ownership checking at call boundaries, including the
//! invocation-local loans that borrowed byte-data arguments activate.

use super::binding::{Availability, Binding, CheckedValue, SourceLoan, SourceLoanId};
use super::diagnostics::error;
use super::loans::{has_active_overlapping_loan, mark_value_sources_moved};
use super::place::source_place;
use super::type_table::TypeTable;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, Function, Param, ParamMode, Type};
use crate::diagnostic::Diagnostic;
use std::collections::HashMap;
mod projected_string_view;

#[allow(clippy::too_many_arguments)]
pub(super) fn check_argument_ownership(
    program: &dyn ProgramSource,
    current: &Function,
    callee: &str,
    arg: &Expr,
    param: &crate::ast::Param,
    actual: Option<&CheckedValue>,
    variables: &mut HashMap<String, Binding>,
    types: &TypeTable<'_>,
    allow_moves: bool,
    implicit_unique_ownership: bool,
    allow_monomorphic_borrowed_bytes_call: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(actual) = actual else {
        return;
    };
    if !types.needs_drop(&actual.ty) {
        return;
    }
    // HIR normalizes every uniquely-owned by-value parameter to an ownership
    // transfer. Replay that normalization at the source boundary so callers
    // cannot retain a string that the resolved callee has consumed.
    let mode = if implicit_unique_ownership
        && param.mode == ParamMode::Value
        && param.ty.is_uniquely_owned()
    {
        ParamMode::Own
    } else {
        param.mode
    };
    match mode {
        ParamMode::Own => {
            if let Some(place) = source_place(arg, variables, types) {
                if variables
                    .get(&place.root)
                    .is_some_and(|binding| has_active_overlapping_loan(binding, &place.projections))
                {
                    diagnostics.push(error(
                        program,
                        "SPX-T265",
                        "move or call transfer would invalidate a lexical byte view",
                        arg.span,
                    ));
                    return;
                }
            }
            if actual.mode != ParamMode::Own {
                if matches!(actual.mode, ParamMode::Borrow | ParamMode::Shared)
                    && source_place(arg, variables, types)
                        .is_some_and(|place| !place.projections.is_empty())
                {
                    diagnostics.push(super::hints::with_optional_help(
                        error(
                            program,
                            "SPX-O108",
                            "cannot move an owned field through a borrowed or shared record",
                            arg.span,
                        ),
                        super::hints::text_values::borrowed_field_help(&actual.ty, arg),
                    ));
                    return;
                }
                diagnostics.push(
                    error(
                        program,
                        "SPX-O102",
                        format!(
                            "argument to `{}.{}` is {}, so `{current_name}` cannot transfer it to `{callee}`",
                            current.name,
                            param.name,
                            actual.mode.text(),
                            current_name = current.name
                        ),
                        arg.span,
                    )
                    .with_help(format!(
                        "provide an owned `{}` value at this ownership boundary",
                        actual.ty
                    )),
                );
            } else if allow_moves || super::contract_owners::local(arg, &actual.ty, variables) {
                mark_value_sources_moved(program, arg, variables, types, diagnostics);
            } else {
                diagnostics.push(error(
                    program,
                    "SPX-O105",
                    format!("contract expression cannot transfer a resource into `{callee}`"),
                    arg.span,
                ));
            }
        }
        ParamMode::Borrow if crate::stdin_stream_ops::ast_is_reader(&param.ty) => {
            if !matches!(actual.mode, ParamMode::Own | ParamMode::Borrow)
                || !matches!(&arg.kind, ExprKind::Var(_))
            {
                diagnostics.push(error(
                    program,
                    "SPX-T270",
                    "streaming stdin inspection requires one available named reader",
                    arg.span,
                ));
            }
        }
        ParamMode::Shared if actual.mode != ParamMode::Shared => diagnostics.push(
            error(
                program,
                "SPX-O103",
                format!("`{callee}` requires shared resource ownership"),
                arg.span,
            )
            .with_help("create or receive an explicitly shared resource before this call"),
        ),
        ParamMode::Borrow
            if super::declared_type::collection_record::vector(types, &param.ty)
                || crate::map_ops::ast_collection(&param.ty) =>
        {
            // The postcondition result has an authenticated provisional slot,
            // not a source local. Admit only the non-consuming length read of
            // a Copy-scalar Vec; the oracle exposes `result` only in ensures.
            // The check of a quantifier (#3076) reads it the same way: the
            // callee has no effect and gives a `bool`, so the result is lent
            // for the call, and neither moved nor kept.
            let quantified = crate::ast::quantifiers::named(callee).is_some()
                && program.functions().iter().any(|function| {
                    function.name == callee
                        && function.effects.is_empty()
                        && function.return_type == Type::Bool
                });
            let result_length = !allow_moves
                && (callee == "vec_len" || quantified)
                && matches!(&arg.kind, ExprKind::Var(name) if name == "result")
                && crate::vec_ops::ast_copy_vec(&actual.ty)
                && actual.ty == current.payload().return_type;
            if !matches!(actual.mode, ParamMode::Own | ParamMode::Borrow)
                || (!result_length
                    && source_place(arg, variables, types).is_none_or(|place| {
                        !place.projections.is_empty()
                            && !source_collection_field_is_admitted(arg, variables, types)
                    }))
            {
                diagnostics.push(error(program, "SPX-O118", "borrowed Vec requires a named carrier or an authenticated collection-record field", arg.span));
            }
        }
        // A bare `Bytes` leaf classifies as an admitted owned-byte record, so
        // exclude it here; the `param.ty == Type::Bytes` arm below owns it and
        // admits exact Bytes field paths of an admitted owned record.
        ParamMode::Borrow
            if param.ty != Type::Bytes
                && (types.is_nested_owned_byte_record(&param.ty)
                    || types.is_flat_owned_byte_variant(&param.ty)
                    || types.is_direct_owned_variant(&param.ty)
                    || super::declared_type::string_record::runtime_admitted(&param.ty, types)) =>
        {
            if !matches!(actual.mode, ParamMode::Own | ParamMode::Borrow)
                || !source_place(arg, variables, types)
                    .is_some_and(|place| place.projections.is_empty())
            {
                diagnostics.push(
                    error(
                        program,
                        "SPX-O118",
                        "borrowed owned-Bytes aggregate argument must be an unprojected named place",
                        arg.span,
                    )
                    .with_help("bind the owned aggregate to a local before borrowing it"),
                );
            }
        }
        ParamMode::Borrow if param.ty == Type::Bytes => {
            let exact_byte_view = crate::byte_ops::by_name(callee).is_some_and(|operation| {
                operation == crate::byte_ops::ByteOp::BytesAsSlice
                    && source_byte_view_place_is_admitted(operation, arg, variables, types)
            });
            if !exact_byte_view
                && !source_borrowed_bytes_call_place_is_admitted(
                    arg,
                    variables,
                    types,
                    allow_monomorphic_borrowed_bytes_call,
                )
            {
                diagnostics.push(
                    error(
                        program,
                        "SPX-T266",
                        "borrowed Bytes call requires an exact admitted storage place",
                        arg.span,
                    )
                    .with_help(
                        "use an owned Bytes local or an exact Bytes field path of an admitted owned record",
                    ),
                );
            }
        }
        // The parser names a lent call result; no engine lends another value.
        ParamMode::Borrow
            if matches!(&param.ty, Type::Named { name, .. } if matches!(name.as_str(), "Box" | "Iter"))
                && !matches!(&arg.kind, ExprKind::Var(_))
                && source_place(arg, variables, types).is_none() =>
        {
            diagnostics.push(
                error(
                    program,
                    "SPX-O118",
                    format!("borrowed `{}` argument must be a name", param.ty),
                    arg.span,
                )
                .with_help("bind the value first, `let item = …;`, and pass `item`"),
            );
        }
        ParamMode::Borrow if types.contains_owned_bytes(&param.ty) => diagnostics.push(
            error(
                program,
                "SPX-O118",
                "borrowed owned-Bytes aggregate is outside the closed flat profile",
                arg.span,
            )
            .with_help("borrow an exact named admitted owned-Bytes aggregate place"),
        ),
        ParamMode::Borrow | ParamMode::Shared | ParamMode::Value => {}
    }
}

pub(super) fn source_borrowed_bytes_call_place_is_admitted(
    expression: &Expr,
    variables: &HashMap<String, Binding>,
    types: &TypeTable<'_>,
    allow_monomorphic_call: bool,
) -> bool {
    if !allow_monomorphic_call {
        return false;
    }
    let Some(place) = source_place(expression, variables, types) else {
        return false;
    };
    if place.ty != Type::Bytes {
        return false;
    }
    if place.projections.is_empty() {
        return matches!(expression.kind, ExprKind::Var(_))
            && matches!(place.mode, ParamMode::Own | ParamMode::Borrow);
    }
    !place.projections.is_empty()
        && place.mode == ParamMode::Own
        && variables.get(&place.root).is_some_and(|binding| {
            binding.mode == ParamMode::Own && types.is_nested_owned_byte_record(&binding.ty)
        })
}

pub(super) fn activate_borrowed_bytes_call_loans(
    program: &dyn ProgramSource,
    arguments: &[Expr],
    parameters: &[Param],
    variables: &mut HashMap<String, Binding>,
    types: &TypeTable<'_>,
) -> Vec<(String, SourceLoanId)> {
    let mut active = Vec::new();
    for (index, (borrowed, parameter)) in arguments.iter().zip(parameters).enumerate() {
        let reader = crate::stdin_stream_ops::ast_is_reader(&parameter.ty)
            && matches!(&borrowed.kind, ExprKind::Var(name) if variables.get(name).is_some_and(|binding| crate::stdin_stream_ops::ast_is_reader(&binding.ty)));
        let collection = (crate::map_ops::ast_collection(&parameter.ty)
            || super::declared_type::collection_record::vector(types, &parameter.ty)
            || super::declared_type::string_record::runtime_admitted(&parameter.ty, types)
            || super::declared_type::collection_outcome::runtime_admitted(types, &parameter.ty))
            && (source_collection_field_is_admitted(borrowed, variables, types)
                || source_place(borrowed, variables, types).is_some_and(|p| {
                    p.projections.is_empty()
                        && p.ty == parameter.ty
                        && matches!(p.mode, ParamMode::Own | ParamMode::Borrow)
                }));
        let text_view = matches!(parameter.ty, Type::Str | Type::SliceU8)
            .then(|| {
                super::loans::local_borrow_origin(
                    program,
                    borrowed,
                    "call view",
                    borrowed.span,
                    variables,
                    types,
                )
            })
            .flatten();
        // The text-keyed map operations declare the map they read by value.
        let lent = parameter.mode == ParamMode::Borrow
            || (parameter.mode == ParamMode::Value
                && crate::map_ops::ast_collection(&parameter.ty));
        if !lent
            || (!reader
                && text_view.is_none()
                && !collection
                && (parameter.ty != Type::Bytes
                    || !source_borrowed_bytes_call_place_is_admitted(
                        borrowed, variables, types, true,
                    )))
        {
            continue;
        }
        let origin = text_view
            .map(|origin| (origin.root, origin.projections))
            .or_else(|| source_place(borrowed, variables, types).map(|p| (p.root, p.projections)));
        let Some((root, projections)) = origin else {
            continue;
        };
        let id = SourceLoanId {
            borrower: format!("borrowed call argument {index}"),
            start: borrowed.span.start,
            end: borrowed.span.end,
        };
        if let Some(owner) = variables.get_mut(&root) {
            owner.active_loans.insert(SourceLoan {
                id: id.clone(),
                projections,
            });
            active.push((root, id));
        }
    }
    active
}

pub(super) fn release_borrowed_bytes_call_loans(
    variables: &mut HashMap<String, Binding>,
    active: &[(String, SourceLoanId)],
) {
    for (root, loan) in active {
        if let Some(owner) = variables.get_mut(root) {
            owner.active_loans.retain(|candidate| candidate.id != *loan);
        }
    }
}

pub(super) fn source_byte_view_place_is_admitted(
    operation: crate::byte_ops::ByteOp,
    expression: &Expr,
    variables: &HashMap<String, Binding>,
    types: &TypeTable<'_>,
) -> bool {
    if operation == crate::byte_ops::ByteOp::Range {
        return match &expression.kind {
            ExprKind::Var(_) => true, // ordinary argument checking owns its type/availability
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } if crate::byte_ops::by_name(name) == Some(crate::byte_ops::ByteOp::BytesAsSlice)
                && type_arguments.is_empty() =>
            {
                matches!(args.as_slice(), [Expr { kind: ExprKind::Var(root), .. }]
                    if variables.get(root).is_some_and(|binding|
                        binding.ty == Type::Bytes && binding.mode == ParamMode::Own
                        && binding.availability == Availability::Available))
            }
            _ => false,
        };
    }
    if operation == crate::byte_ops::ByteOp::StrAsBytes {
        if super::record_traversal::project(expression, variables, types)
            .is_some_and(|(_, value)| value.ty == Type::Str)
        {
            return true;
        }
        if let ExprKind::Call {
            name,
            type_arguments,
            args,
        } = &expression.kind
        {
            if name == crate::vec_ops::string_slot::NAME {
                return super::string_slot::root(type_arguments, args, variables).is_some();
            }
            if name == crate::vec_field::NAME {
                return super::vec_field::signature(types, type_arguments, args, expression.span)
                    .is_some_and(|(_, result)| result == Type::Str)
                    && args
                        .first()
                        .and_then(|arg| source_place(arg, variables, types))
                        .is_some();
            }
            if crate::byte_ops::by_name(name) == Some(crate::byte_ops::ByteOp::StringAsStr)
                && type_arguments.is_empty()
            {
                let [owner] = args.as_slice() else {
                    return false;
                };
                return source_place(owner, variables, types).is_some_and(|place| {
                    (place.projections.is_empty()
                        && place.ty == Type::String
                        && place.mode == ParamMode::Own
                        && matches!(owner.kind, ExprKind::Var(_)))
                        || projected_string_view::admitted(&place, variables, types)
                });
            }
        }
    }
    let Some(place) = source_place(expression, variables, types) else {
        return false;
    };
    if place.projections.is_empty() {
        return matches!(expression.kind, ExprKind::Var(_));
    }
    if operation == crate::byte_ops::ByteOp::StringAsStr {
        return projected_string_view::admitted(&place, variables, types);
    }
    operation == crate::byte_ops::ByteOp::BytesAsSlice
        && !place.projections.is_empty()
        && place.ty == Type::Bytes
        && variables.get(&place.root).is_some_and(|binding| {
            binding.mode == ParamMode::Own && types.is_nested_owned_byte_record(&binding.ty)
        })
}

fn source_collection_field_is_admitted(
    expression: &Expr,
    variables: &HashMap<String, Binding>,
    types: &TypeTable<'_>,
) -> bool {
    let Some(place) = source_place(expression, variables, types) else {
        return false;
    };
    !place.projections.is_empty()
        && matches!(place.mode, ParamMode::Own | ParamMode::Borrow)
        && (super::declared_type::collection_record::vector(types, &place.ty)
            || crate::map_ops::ast_collection(&place.ty))
        && variables.get(&place.root).is_some_and(|root| {
            matches!(root.mode, ParamMode::Own | ParamMode::Borrow)
                && (super::declared_type::collection_record::admitted(&root.ty, types)
                    || super::declared_type::string_record::admitted(&root.ty, types))
        })
}
