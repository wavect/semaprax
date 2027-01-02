//! Map the authored bound to the concrete functions present in checked HIR.
//! Files without bounds retain their graph bytes.
use crate::ast::Program;
use crate::bounded_output::BudgetedJoin as _;
use crate::diagnostic::quote_json;
use crate::parser::protocol_bounds::instance_id;

pub(super) fn attach(program: &Program, mut graph: String) -> String {
    let mut rows = Vec::new();
    for function in &program.functions {
        let Some(name) = function.protocol_bound() else {
            continue;
        };
        let Some(protocol) = program.protocols.iter().find(|p| p.name == name) else {
            continue;
        };
        let instances: Vec<_> = program
            .implementations
            .iter()
            .filter(|item| item.protocol_id == protocol.stable_id)
            .map(|item| {
                format!(
                    "{{\"receiver\":{},\"implementation\":{},\"function\":{}}}",
                    quote_json(&item.receiver_id),
                    quote_json(&item.stable_id),
                    quote_json(&instance_id(function, item)),
                )
            })
            .collect();
        rows.push(format!(
            "{{\"function\":{},\"parameter\":{},\"protocol\":{},\"instances\":[{}]}}",
            quote_json(&function.stable_id),
            quote_json(&function.type_parameters[0].name),
            quote_json(&protocol.stable_id),
            instances.budgeted_join(","),
        ));
    }
    if !rows.is_empty() && graph.pop() == Some('}') {
        graph.push_str(&format!(
            ",\"protocol_bounds\":[{}]}}",
            rows.budgeted_join(",")
        ));
    }
    let fields = crate::parser::protocol_bounds::field_instances(program);
    if !fields.is_empty() && graph.pop() == Some('}') {
        graph.push_str(",\"field_bounds\":");
        graph.push_str(&serde_json::to_string(&fields).expect("JSON values serialize"));
        graph.push('}');
    }
    let options = crate::parser::protocol_bounds::option_instances(program);
    if !options.is_empty() && graph.pop() == Some('}') {
        graph.push_str(",\"option_instances\":");
        graph.push_str(&serde_json::to_string(&options).expect("JSON values serialize"));
        graph.push('}');
    }
    let effects = crate::parser::protocol_bounds::effect_instances(program);
    if !effects.is_empty() && graph.pop() == Some('}') {
        graph.push_str(",\"effect_instances\":");
        graph.push_str(&serde_json::to_string(&effects).expect("JSON values serialize"));
        graph.push('}');
    }
    graph
}
