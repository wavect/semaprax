//! Dashboard parameters bind only to aggregates of the current entity.
//! In particular there is no fallback to v2 child rollups or account bindings.
use super::{
    shape_error, snake, translate::js_string, Bound, ComputedSignature, Entity, Function,
    ParamMode, Presentation, Translator, Ty, Type,
};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeMap;

const HELP: &str = "use one unambiguous i64 parameter per aggregate: count_rows, count_<stored bool>, count_<stored enum>_<snake_case case>, or sum_<stored i64>; references and computed fields are unavailable";

fn input(name: &str, entity: &Entity, enums: &BTreeMap<String, Vec<String>>) -> Option<String> {
    // Match whole spellings. Splitting on an underscore would be ambiguous
    // for both field names and variant cases containing several words.
    let mut matched = Vec::new();
    if name == "count_rows" {
        matched.push(String::from("kind: \"count\""));
    }
    for field in &entity.fields {
        if field.name == name {
            return None;
        }
        if field.reference.is_some() {
            continue;
        }
        let key = field.name.as_str();
        match &field.ty {
            Ty::Int if name.strip_prefix("sum_") == Some(key) => {
                matched.push(format!("kind: \"sum\", field: {}", js_string(key)));
            }
            Ty::Bool if name.strip_prefix("count_") == Some(key) => {
                matched.push(format!("kind: \"bool\", field: {}", js_string(key)));
            }
            Ty::Enum(ty) => {
                let Some(case_name) = name
                    .strip_prefix("count_")
                    .and_then(|rest| rest.strip_prefix(key))
                    .and_then(|rest| rest.strip_prefix('_'))
                else {
                    continue;
                };
                for case in enums.get(ty)? {
                    if snake(case) == case_name {
                        matched.push(format!(
                            "kind: \"case\", field: {}, value: {}",
                            js_string(key),
                            js_string(case)
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    let [descriptor] = matched.as_slice() else {
        return None;
    };
    Some(format!("{{ name: {}, {descriptor} }}", js_string(name)))
}

pub(super) fn project<'a>(
    function: &'a Function,
    index: usize,
    entity: &Entity,
    signatures: &[ComputedSignature],
    enums: &BTreeMap<String, Vec<String>>,
    translator: &mut Translator<'a>,
) -> Result<String, Vec<Diagnostic>> {
    let mut inputs = Vec::new();
    let mut bound = Vec::new();
    for param in &function.params {
        let descriptor = input(&param.name, entity, enums)
            .filter(|_| {
                param.mode == ParamMode::Value
                    && param.ty == Type::I64
                    && !signatures
                        .iter()
                        .any(|s| s.entity == index && s.name == param.name)
            })
            .ok_or_else(|| {
                vec![shape_error(
                    format!(
                        "parameter `{}` of `{}` does not identify a unique stored aggregate",
                        param.name, function.name
                    ),
                    param.span,
                    HELP,
                )]
            })?;
        inputs.push(descriptor);
        bound.push(Bound {
            name: param.name.clone(),
            js: format!("r.{}", param.name),
            ty: Ty::Int,
            field: false,
        });
    }
    let render = translator.presentation(function, &bound, Presentation::Summary)?;
    Ok(format!(
        "{{ inputs: [{}], render: {render} }}",
        inputs.join(", ")
    ))
}
