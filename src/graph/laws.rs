//! The laws of a file (`docs/FILE-LAWS-V1.md`).
//!
//! Checked HIR holds a law as the function it samples as. Like the test inputs,
//! the trailing member is additive and keeps the selected schema; a program
//! without laws keeps its bytes.
use crate::ast::Program;
use crate::bounded_output::BudgetedJoin as _;
use crate::diagnostic::quote_json;

pub(super) fn attach(program: &Program, mut graph: String) -> String {
    let laws: Vec<_> = program
        .functions
        .iter()
        .filter(|function| function.is_law())
        .map(|law| quote_json(&law.stable_id))
        .collect();
    if !laws.is_empty() && graph.pop() == Some('}') {
        graph.push_str(&format!(",\"laws\":[{}]}}", laws.budgeted_join(",")));
    }
    graph
}
