//! A checked caller constructs the option. Only the original argument is
//! visible in property reports. The interpreter still owns all values.
use super::*;
use crate::ast::TypeDeclarationKind;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shape {
    record: Option<Arc<(String, String)>>,
    text: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sample {
    shape: Shape,
    payload: Option<Value>,
}

impl Shape {
    pub(super) fn select(program: &Program, f: &Function) -> Option<Self> {
        let [param] = f.params.as_slice() else {
            return None;
        };
        if f.is_law()
            || !f.type_parameters.is_empty()
            || !f.effects.is_empty()
            || !f.requires.is_empty()
            || !is_admitted_scalar(&f.return_type)
        {
            return None;
        }
        let Type::Named { name, arguments } = &param.ty else {
            return None;
        };
        let (record, ty) = if arguments.is_empty() {
            let item = program.types.iter().find(|t| t.name == *name)?;
            if !item.type_parameters.is_empty() || !item.invariants().is_empty() {
                return None;
            }
            let TypeDeclarationKind::Record { fields } = &item.kind else {
                return None;
            };
            let [field] = fields.as_slice() else {
                return None;
            };
            (
                Some(Arc::new((name.clone(), field.name.clone()))),
                &field.ty,
            )
        } else {
            (None, &param.ty)
        };
        let Type::Named { name, arguments } = ty else {
            return None;
        };
        if name != "Option" {
            return None;
        }
        let text = match (param.mode, arguments.as_slice()) {
            (ParamMode::Value, [Type::I64]) => false,
            (ParamMode::Own, [Type::String]) => true,
            _ => return None,
        };
        Some(Self { record, text })
    }

    fn wrap(&self, value: String) -> String {
        match &self.record {
            Some(pair) => format!("{} {{ {}: {value} }}", pair.0, pair.1),
            None => value,
        }
    }

    pub(super) fn caller(&self, name: &str, id: &str, helper: &str) -> String {
        let ty = if self.text { "string" } else { "i64" };
        let some = self.wrap(format!(
            "Option<{ty}>::Some {{ value: semaprax_property_payload }}"
        ));
        let none = self.wrap(format!("Option<{ty}>::None {{}}"));
        format!(
            "\n@id(\"{id}\")\nfn {helper}(semaprax_property_present: bool, semaprax_property_payload: {ty}) -> i64 {{\n    let semaprax_property_result = if semaprax_property_present {{ {name}({some}) }} else {{ {name}({none}) }};\n    0\n}}\n"
        )
    }

    pub(super) fn sample(&self, stream: &mut u64, index: usize) -> Value {
        let kind = if self.text {
            InputKind::Text
        } else {
            InputKind::Int
        };
        Value::Optional(Box::new(Sample {
            shape: self.clone(),
            payload: index.checked_sub(1).map(|i| input_value(kind, stream, i)),
        }))
    }
}

impl Sample {
    pub(super) fn render(&self) -> String {
        self.shape.wrap(match &self.payload {
            None => "None".to_owned(),
            // The whole argument is source text. JSON escaping would render
            // NUL as \u0000, which cannot be pasted into a SEMAPRAX call.
            Some(Value::Text(text)) => format!("Some({})", format::canonical_string(text)),
            Some(value) => format!("Some({})", value.render()),
        })
    }

    pub(super) fn arguments(&self) -> Environment {
        // The absent branch ignores the placeholder. It is still typed and
        // checked like any other argument to the generated caller.
        let payload = self.payload.clone().unwrap_or_else(|| {
            if self.shape.text {
                Value::Text("".into())
            } else {
                Value::Int(0)
            }
        });
        vec![
            (
                "semaprax_property_present".into(),
                Value::Bool(self.payload.is_some()),
            ),
            ("semaprax_property_payload".into(), payload),
        ]
    }
}
