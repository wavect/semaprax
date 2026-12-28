//! Contract-failure status emission for one native function.
use super::*;

/// `SPX_STATUS_ARGUMENTS_MAX_BYTES` of the status runtime.
const MAX_ARGUMENT_BYTES: usize = 1024;

pub(super) fn contract_label<'a>(
    expression: &'a ResolvedExpr,
    labels: &'a HashMap<ExpressionId, String>,
) -> &'a str {
    labels
        .get(&expression.id)
        .map_or_else(|| expression.id.as_str(), String::as_str)
}

pub(super) fn emit_contract_status<O: COutput>(
    emitter: &mut CEmitter<'_, O>,
    function: &ResolvedFunction,
    code: &str,
    phase: &str,
    expression: &str,
) {
    let mut format = String::new();
    let mut values = String::new();
    // The label of a loop check has the clause and the step.
    let check = crate::ast::loop_invariants::check(function.id.as_str());
    // A false `forall` is a clause of the function that states it.
    let quantified = crate::ast::quantifiers::check(function.id.as_str());
    let (phase, owner) = match (check, quantified) {
        (Some(check), _) => ("invariant", check.function),
        (None, Some(quantified)) => (quantified.phase, quantified.function),
        (None, None) => (phase, function.id.as_str()),
    };
    let shown = if check.is_some() {
        0
    } else {
        function.params.len()
    };
    let params = &function.params[..shown];
    for (index, param) in params.iter().enumerate() {
        if index != 0 {
            format.push_str(", ");
        }
        format.push_str(&param.name);
        format.push_str(" = ");
        match &param.ty {
            ResolvedType::I64 => {
                format.push_str("%lld");
                values.push_str(&format!(", (long long)spx_param_{index}"));
            }
            ResolvedType::I32 => {
                format.push_str("%d");
                values.push_str(&format!(", (int)spx_param_{index}"));
            }
            ResolvedType::U8 | ResolvedType::U32 | ResolvedType::Char => {
                format.push_str("%u");
                values.push_str(&format!(", (unsigned int)spx_param_{index}"));
            }
            ResolvedType::Usize => {
                format.push_str("%llu");
                values.push_str(&format!(", (unsigned long long)spx_param_{index}"));
            }
            ResolvedType::Bool => {
                format.push_str("%s");
                values.push_str(&format!(", spx_param_{index} ? \"true\" : \"false\""));
            }
            ResolvedType::F32 => {
                format.push_str("%.9g");
                values.push_str(&format!(", (double)spx_param_{index}"));
            }
            ResolvedType::F64 => {
                format.push_str("%.17g");
                values.push_str(&format!(", spx_param_{index}"));
            }
            _ => format.push_str("<data>"),
        }
    }
    if format.is_empty() {
        format.push_str("none");
    }
    // Rendered values take at most 32 bytes each. A list that can outgrow the
    // detail is cut with an ellipsis, so the failure keeps its own status.
    let refusal = if format.len() + 32 * params.len() < MAX_ARGUMENT_BYTES {
        "spx_runtime_invariant_failure(\"contract argument formatting overflow\");".to_owned()
    } else {
        let end = MAX_ARGUMENT_BYTES - 1;
        format!(
            "{{ for (size_t spx_at = {}u; spx_at < {end}u; ++spx_at) spx_contract_arguments[spx_at] = '.'; spx_contract_arguments[{end}] = '\\0'; }}",
            end - 3
        )
    };
    emitter.line("char spx_contract_arguments[SPX_STATUS_ARGUMENTS_MAX_BYTES];");
    emitter.line(&format!(
        "int spx_contract_arguments_written = snprintf(spx_contract_arguments, sizeof spx_contract_arguments, \"{}\"{});",
        c_string(&format), values
    ));
    emitter.line(&format!("if (spx_contract_arguments_written < 0 || (size_t)spx_contract_arguments_written >= sizeof spx_contract_arguments) {refusal}"));
    emitter.line(&format!(
        "spx_status = spx_rt_contract_with_arguments(spx_ctx, {code}, \"{phase}\", \"{}\", \"{}\", spx_contract_arguments);",
        c_string(owner),
        c_string(expression)
    ));
}
