//! The inputs a test declares with `@given_…` and the outputs it expects with
//! `@expect_…`.
//!
//! They answer the effects a test names and grant none, so checked HIR and
//! ordinary code do not carry them. Like the audited calls, the trailing member
//! is additive and keeps the selected schema; a program without these
//! attributes keeps its bytes. Tests and attributes stay in source order, the
//! order `fmt` keeps.
use crate::ast::Program;
use crate::bounded_output::BudgetedJoin as _;
use crate::diagnostic::quote_json;

pub(super) fn attach(program: &Program, mut graph: String) -> String {
    let mut tests = Vec::new();
    for function in &program.functions {
        let Some(inputs) = function.test_inputs() else {
            continue;
        };
        let attributes: Vec<_> = inputs
            .items
            .iter()
            .map(|item| {
                let values: Vec<_> = item.values.iter().map(|value| quote_json(value)).collect();
                format!(
                    "{{\"attribute\":\"{}\",\"values\":[{}]}}",
                    item.kind.name(),
                    values.budgeted_join(",")
                )
            })
            .collect();
        tests.push(format!(
            "{{\"function\":{},\"attributes\":[{}]}}",
            quote_json(&function.stable_id),
            attributes.budgeted_join(",")
        ));
    }
    if !tests.is_empty() && graph.pop() == Some('}') {
        graph.push_str(&format!(
            ",\"test_inputs\":{{\"authority\":\"none\",\"tests\":[{}]}}}}",
            tests.budgeted_join(",")
        ));
    }
    graph
}
