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
                if let [argument] = args.as_slice() {
                    if let ResolvedExprKind::Place(place) = &argument.kind {
                        if argument.ty == hir::ResolvedType::Bytes {
                            write!(output, ",\"transfer\":{{\"mode\":\"own\",\"source\":{},\"commit\":\"call\",\"span\":[{},{}]}}",
                                quote_json(place.root.as_str()),argument.span.start,argument.span.end).unwrap();
                        }
                    }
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
