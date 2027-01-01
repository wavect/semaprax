//! Shared ordinary function writer; embedded Agent bodies are not a second projection.
use super::super::*;
use crate::ast::{Function, FunctionAnnex};

/// Hide only the exact leading calls still represented by this signature.
/// An AST edit to a guard must remain visible in the canonical projection.
fn refinements(function: &Function) -> (&[(usize, String)], Option<&str>) {
    let Some(FunctionAnnex::Refined { inputs, result }) = function.follows.as_deref() else {
        return (&[], None);
    };
    let guard = |clause: Option<&crate::ast::Expr>, predicate: &str, value: &str| {
        matches!(clause.map(|e| &e.kind),
            Some(crate::ast::ExprKind::Call { name, args, type_arguments })
            if name == predicate && type_arguments.is_empty()
                && matches!(args.as_slice(), [arg] if matches!(&arg.kind,
                    crate::ast::ExprKind::Var(v) if v == value)))
    };
    let preserved = inputs.iter().enumerate().all(|(index, (position, name))| {
        function
            .params
            .get(*position)
            .is_some_and(|param| guard(function.requires.get(index), name, &param.name))
    });
    let result = result
        .as_deref()
        .filter(|name| guard(function.ensures.first(), name, "result"));
    (if preserved { inputs } else { &[] }, result)
}

pub(in super::super) fn write_function(
    function: &crate::ast::Function,
    output: &mut impl std::fmt::Write,
    placement: &comments::Placement,
    depth: usize,
    pairs: bool,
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
    if matches!(function.follows.as_deref(), Some(FunctionAnnex::Refinement))
        && function.params.len() == 1
        && function.requires.is_empty()
        && function.ensures.is_empty()
        && function.effects.is_empty()
        && function.return_type == crate::ast::Type::Bool
    {
        write!(output, "type {} = ", function.name).unwrap();
        write_type(output, &function.params[0].ty);
        output.write_str(" where ").unwrap();
        write_expr(output, function.proposition(), 0);
        writeln!(output, ";").unwrap();
        placement.trailing(output, function.span.start, depth);
        return;
    }
    let (inputs, result) = refinements(function);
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
    } else if let (Some(fields), [parameter]) =
        (function.field_bound(), function.type_parameters.as_slice())
    {
        write!(output, "<{}: has ", parameter.name).unwrap();
        for (index, field) in fields.iter().enumerate() {
            let separator = if index > 0 { ", " } else { "" };
            write!(output, "{separator}{}: ", field.name).unwrap();
            write_type(output, &field.ty);
        }
        output.write_char('>').unwrap();
    } else {
        write_type_parameters(output, &function.type_parameters);
    }
    output.write_char('(').unwrap();
    for (index, param) in function.params.iter().enumerate() {
        if index > 0 {
            output.write_str(", ").unwrap();
        }
        write!(output, "{}: {}", param.name, param.mode.source_prefix()).unwrap();
        if let Some((_, name)) = inputs.iter().find(|(position, _)| *position == index) {
            output.write_str(name).unwrap();
        } else {
            write_type(output, &param.ty);
        }
    }
    output.write_char(')').unwrap();
    if !function.is_law() {
        output.write_str(" -> ").unwrap();
        if let Some(name) = result {
            output.write_str(name).unwrap();
        } else {
            write_type(output, &function.return_type);
        }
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
    write_indented_function_body(output, &function.body, depth + 1, placement, pairs);

    placement.trailing(output, function.span.start, depth);
}

pub(in super::super) fn write_contracts(
    function: &crate::ast::Function,
    output: &mut impl std::fmt::Write,
    depth: usize,
) {
    let (inputs, result) = refinements(function);
    for contract in function.requires.iter().skip(inputs.len()) {
        let _expression_scope = expression_statement::function_scope(contract, &function.params);
        write_indent(output, depth);
        write!(output, "requires ").unwrap();
        write_record_literal_delimited_expr(output, contract);
        writeln!(output).unwrap();
    }
    if function.is_law() {
        return;
    }
    for contract in function.ensures.iter().skip(usize::from(result.is_some())) {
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
