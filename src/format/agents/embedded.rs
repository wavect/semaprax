//! Shared ordinary function writer; embedded Agent bodies are not a second projection.
use super::super::*;

pub(in super::super) fn write_function(
    function: &crate::ast::Function,
    output: &mut impl std::fmt::Write,
    placement: &comments::Placement,
    depth: usize,
) {
    let _function_scope = expression_statement::whole_function_scope(function);
    placement.leading(output, function.span.start, depth);
    write_indent(output, depth);
    if function.explicit_id {
        write!(output, "@id(\"").unwrap();
        write_escaped(output, &function.stable_id);
        writeln!(output, "\")").unwrap();
        write_indent(output, depth);
    }
    for input in function
        .test_inputs()
        .map_or(&[][..], |inputs| &inputs.items)
    {
        write_test_input(output, input);
        writeln!(output).unwrap();
        write_indent(output, depth);
    }
    let keyword = if function.is_law() { "law" } else { "fn" };
    write!(output, "{keyword} {}", function.name).unwrap();
    if let (Some(bound), [parameter]) = (
        function.protocol_bound(),
        function.type_parameters.as_slice(),
    ) {
        write!(output, "<{}: {bound}>", parameter.name).unwrap();
    } else {
        write_type_parameters(output, &function.type_parameters);
    }
    output.write_char('(').unwrap();
    for (index, param) in function.params.iter().enumerate() {
        if index > 0 {
            output.write_str(", ").unwrap();
        }
        write!(output, "{}: {}", param.name, param.mode.source_prefix()).unwrap();
        write_type(output, &param.ty);
    }
    output.write_char(')').unwrap();
    if !function.is_law() {
        output.write_str(" -> ").unwrap();
        write_type(output, &function.return_type);
    }
    writeln!(output).unwrap();
    if !function.effects.is_empty() {
        write_indent(output, depth + 1);
        write!(output, "uses {{ ").unwrap();
        write_joined(output, &function.effects, ", ");
        writeln!(output, " }}").unwrap();
    }
    if let Some(yields) = &function.yields {
        write_indent(output, depth + 1);
        write!(output, "yields ").unwrap();
        write_type(output, &yields.request_type);
        write!(output, " -> ").unwrap();
        write_type(output, &yields.response_type);
        writeln!(output).unwrap();
    }
    if let Some(follows) = function.session_follows() {
        write_indent(output, depth + 1);
        write!(output, "follows session protocol \"").unwrap();
        write_escaped(output, &follows.protocol_id);
        writeln!(output, "\"").unwrap();
    }
    write_contracts(function, output, depth + 1);
    let _expression_scope = expression_statement::function_scope(&function.body, &function.params);
    write_indent(output, depth);
    if depth == 0 {
        write_function_body(output, &function.body, placement);
    } else {
        write_indented_function_body(output, &function.body, depth + 1, placement);
    }

    placement.trailing(output, function.span.start, depth);
}

pub(in super::super) fn write_contracts(
    function: &crate::ast::Function,
    output: &mut impl std::fmt::Write,
    depth: usize,
) {
    for contract in &function.requires {
        let _expression_scope = expression_statement::function_scope(contract, &function.params);
        write_indent(output, depth);
        write!(output, "requires ").unwrap();
        write_record_literal_delimited_expr(output, contract);
        writeln!(output).unwrap();
    }
    if function.is_law() {
        return;
    }
    for contract in &function.ensures {
        let _expression_scope = expression_statement::function_scope(contract, &function.params);
        write_indent(output, depth);
        write!(output, "ensures ").unwrap();
        write_record_literal_delimited_expr(output, contract);
        writeln!(output).unwrap();
    }
    if let Some(measure) = crate::ast::measure::of(&function.body) {
        let _expression_scope = expression_statement::function_scope(measure, &function.params);
        write_indent(output, depth);
        write!(output, "decreases ").unwrap();
        write_record_literal_delimited_expr(output, measure);
        writeln!(output).unwrap();
    }
}
