//! The records and variants that opt in to `==` and `!=` with `: Eq`
//! (`docs/RECORD-INVARIANTS-V1.md`).
//!
//! A comparison stays an ordinary `binary` node over two nominal operands. The
//! trailing member is additive and keeps the selected schema; a program without
//! an opt-in keeps its bytes.
use crate::ast::Program;
use crate::bounded_output::BudgetedJoin as _;
use crate::diagnostic::quote_json;

pub(super) fn attach(program: &Program, mut graph: String) -> String {
    let types: Vec<_> = program
        .types
        .iter()
        .filter(|declaration| declaration.derives_equality())
        .map(|declaration| quote_json(&declaration.stable_id))
        .collect();
    if !types.is_empty() && graph.pop() == Some('}') {
        graph.push_str(&format!(
            ",\"derived_equality\":[{}]}}",
            types.budgeted_join(",")
        ));
    }
    graph
}
