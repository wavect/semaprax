//! Derived from validated HIR. No stored edge or source spelling controls execution.
use super::*;

pub(super) fn append(
    output: &mut impl Write,
    requires: &[ResolvedExpr],
    body: &ResolvedExpr,
    ensures: &[ResolvedExpr],
) {
    let mut first = true;
    let mut pending = Vec::new();
    for root in requires.iter().chain(std::iter::once(body)).chain(ensures) {
        pending.push(root);
        while let Some(expr) = pending.pop() {
            if let ResolvedExprKind::Closure { body, .. } = &expr.kind {
                pending.push(body);
            }
            hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
            let ResolvedExprKind::Block { statements, tail } = &expr.kind else {
                continue;
            };
            if !matches!(
                statements.first(),
                Some(ResolvedStatement::Let { task: true, .. })
            ) {
                continue;
            }
            let ResolvedExprKind::Place(join) = &tail.kind else {
                continue;
            };
            if first {
                output.write_str(",\"task_scopes\":[").unwrap();
                first = false;
            } else {
                output.write_char(',').unwrap();
            }
            write!(output, "{{\"schema\":\"semaprax.task-scope.v1\",\"id\":{},\"schedule\":\"source_order\",\"span\":[{},{}],\"join\":{},\"join_span\":[{},{}],\"tasks\":[",
                quote_json(expr.id.as_str()),expr.span.start,expr.span.end,
                quote_json(join.root.as_str()),tail.span.start,tail.span.end).unwrap();
            let mut earlier = BTreeSet::new();
            for (index, statement) in statements.iter().enumerate() {
                let ResolvedStatement::Let {
                    binding,
                    value,
                    span,
                    ..
                } = statement
                else {
                    continue;
                };
                let ResolvedExprKind::Call { callee, args, .. } = &value.kind else {
                    continue;
                };
                if index > 0 {
                    output.write_char(',').unwrap();
                }
                write!(output, "{{\"id\":{},\"name\":{},\"call\":{},\"callee\":{},\"type\":{},\"span\":[{},{}],\"dependencies\":[",
                    quote_json(binding.id.as_str()),quote_json(&binding.name),
                    quote_json(value.id.as_str()),quote_json(callee.as_str()),
                    quote_json(&binding.ty.identity_key()),span.start,span.end).unwrap();
                let mut separator = "";
                for (argument, arg) in args.iter().enumerate() {
                    if let ResolvedExprKind::Place(place) = &arg.kind {
                        if earlier.contains(&place.root) {
                            write!(output, "{separator}{{\"task\":{},\"argument\":{argument},\"span\":[{},{}]}}",
                                quote_json(place.root.as_str()),arg.span.start,arg.span.end).unwrap();
                            separator = ",";
                        }
                    }
                }
                output.write_char(']').unwrap();
                // Checked multi-capture calls contain only shared whole views
                // or only disjoint owners, besides scalars. Keep a separate
                // entry for each argument even when several positions name the
                // same binding. A stage of the owned chain has one argument.
                let multiple = args
                    .iter()
                    .filter(|arg| {
                        arg.ty == hir::ResolvedType::SliceU8
                            || arg.ownership == hir::OwnershipMode::Own
                    })
                    .count()
                    > 1;
                if multiple {
                    output.write_str(",\"captures\":[").unwrap();
                }
                let mut separator = "";
                for (position, argument) in args.iter().enumerate() {
                    if let ResolvedExprKind::Place(place) = &argument.kind {
                        // An outer input with an i64 result is a capture. Stages
                        // of the owned chain keep their `transfer` fact: the
                        // last reads a sibling and all earlier stages return Bytes.
                        // The task validator has checked the complete owner
                        // type. Both buffers and record subtrees carry paths.
                        let owner = argument.ownership == hir::OwnershipMode::Own
                            && matches!(
                                argument.ty,
                                hir::ResolvedType::Bytes | hir::ResolvedType::Nominal { .. }
                            );
                        let admitted = place.projections.is_empty()
                            || (owner
                                && place
                                    .projections
                                    .iter()
                                    .all(|step| matches!(step, hir::PlaceProjection::Field(_))));
                        let outer = admitted
                            && value.ty == hir::ResolvedType::I64
                            && !earlier.contains(&place.root);
                        if outer && (owner || argument.ty == hir::ResolvedType::SliceU8) {
                            if multiple {
                                output.write_str(separator).unwrap();
                                separator = ",";
                            } else {
                                output.write_str(",\"capture\":").unwrap();
                            }
                            append_capture(output, value, callee, position, argument, place);
                        } else if argument.ty == hir::ResolvedType::Bytes {
                            write!(output, ",\"transfer\":{{\"mode\":\"own\",\"source\":{},\"commit\":\"call\",\"span\":[{},{}]}}",
                                quote_json(place.root.as_str()),argument.span.start,argument.span.end).unwrap();
                        }
                    }
                }
                if multiple {
                    output.write_char(']').unwrap();
                }
                output.write_char('}').unwrap();
                earlier.insert(&binding.id);
            }
            output.write_str("]}").unwrap();
        }
    }
    if !first {
        output.write_char(']').unwrap();
    }
}

/// Describe one non-scalar outer argument of a task by naming checked records, never
/// by copying or deriving an order. An owner commits at the `call_commit` of
/// this call in the caller's cleanup plan, and the callee's own plan then
/// orders its cleanup. A view is lent until the point after the call, in the
/// loan plan's point vocabulary. It has no cleanup action, and its owner stays
/// in the caller's plan. A function whose views are all borrow-rooted has an
/// empty loan plan, so the fact does not claim a recorded loan.
fn append_capture(
    output: &mut impl Write,
    call: &ResolvedExpr,
    callee: &DeclarationId,
    position: usize,
    argument: &ResolvedExpr,
    place: &hir::Place,
) {
    let owned = argument.ownership == hir::OwnershipMode::Own;
    write!(
        output,
        "{{\"mode\":{},\"source\":{}",
        quote_json(if owned { "own" } else { "borrow" }),
        quote_json(place.root.as_str()),
    )
    .unwrap();
    // Only a projected move carries the path: the stable field declaration
    // IDs from `source` to the moved field, in order. A whole capture keeps
    // its earlier bytes.
    if !place.projections.is_empty() {
        output.write_str(",\"projections\":[").unwrap();
        let mut separator = "";
        for step in &place.projections {
            if let hir::PlaceProjection::Field(field) = step {
                write!(output, "{separator}{}", quote_json(field.as_str())).unwrap();
                separator = ",";
            }
        }
        output.write_char(']').unwrap();
    }
    write!(
        output,
        ",\"argument\":{position},\"span\":[{},{}]",
        argument.span.start, argument.span.end
    )
    .unwrap();
    let call = quote_json(call.id.as_str());
    if owned {
        write!(
            output,
            ",\"commit\":{{\"kind\":\"call_commit\",\"call\":{call},\"parameter_index\":{position}}},\"cleanup_order\":{{\"kind\":\"cleanup_plan\",\"function\":{}}}}}",
            quote_json(callee.as_str())
        )
        .unwrap();
    } else {
        write!(
            output,
            ",\"borrow_end\":{{\"expression\":{call},\"phase\":\"after\"}},\"cleanup_order\":null}}"
        )
        .unwrap();
    }
}
