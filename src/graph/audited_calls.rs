//! Reasons recorded with `@audit("reason")` in front of a call.
//!
//! A reason is source provenance: checked HIR, admission and generated code do
//! not carry it. Like the `unsafe` node, the trailing member is additive and
//! keeps the selected schema; a program without a reason keeps its bytes.
use crate::ast::{AuditedCall, ExprKind, LetSyntax, Program, Statement, TypeDeclarationKind};
use crate::bounded_output::BudgetedJoin as _;
use crate::diagnostic::quote_json;

pub(super) fn attach(program: &Program, mut graph: String) -> String {
    let methods = program
        .types
        .iter()
        .flat_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        });
    let mut rows = Vec::new();
    for function in program.functions.iter().chain(methods) {
        function.body.visit_all_nodes(&mut |node| {
            let ExprKind::Block { statements, .. } = &node.kind else {
                return;
            };
            for statement in statements {
                let Statement::Let {
                    syntax: LetSyntax::Audited(audited),
                    value,
                    ..
                } = statement
                else {
                    continue;
                };
                let called = match AuditedCall::call(value).map(|call| &call.kind) {
                    Some(ExprKind::Call { name, .. }) => name,
                    Some(ExprKind::MethodCall { method, .. }) => method,
                    _ => continue,
                };
                let row = format!(
                    "{{\"function\":{},\"call\":{},\"reason\":{}}}",
                    quote_json(&function.stable_id),
                    quote_json(called),
                    quote_json(audited.reason())
                );
                rows.push((value.span.start, row));
            }
        });
    }
    // The visitor is not in source order.
    rows.sort();
    let rows: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
    if !rows.is_empty() && graph.pop() == Some('}') {
        graph.push_str(&format!(
            ",\"audited_calls\":{{\"authority\":\"none\",\"calls\":[{}]}}}}",
            rows.budgeted_join(",")
        ));
    }
    graph
}
