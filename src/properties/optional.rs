//! A checked caller constructs the input. Property reports expose only the
//! original argument, in declaration order. The interpreter owns all values.
use super::*;
use crate::ast::TypeDeclarationKind;
use std::sync::Arc;

/// At most sixteen scalar parameters in the checked caller. Each optional
/// field contributes a presence flag and a payload, regardless of the others.
const MAX_FIELDS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shape {
    record: Option<Arc<str>>,
    fields: Arc<[Field]>,
    prefix: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
struct Field {
    name: String,
    kind: InputKind,
    optional: bool,
}

impl Field {
    fn select(name: &str, ty: &Type) -> Option<Self> {
        let (payload, optional) = match ty {
            Type::Named { name, arguments } if name == "Option" => {
                let [payload] = arguments.as_slice() else {
                    return None;
                };
                (payload, true)
            }
            _ => (ty, false),
        };
        let kind = match payload {
            Type::I64 => InputKind::Int,
            Type::Bool => InputKind::Bool,
            Type::String => InputKind::Text,
            _ => return None,
        };
        Some(Self {
            name: name.into(),
            kind,
            optional,
        })
    }

    fn ty(&self) -> &'static str {
        match self.kind {
            InputKind::Int => "i64",
            InputKind::Bool => "bool",
            InputKind::Text => "string",
            _ => unreachable!("checked field payload"),
        }
    }

    fn initial(&self) -> Value {
        match self.kind {
            InputKind::Int => Value::Int(0),
            InputKind::Bool => Value::Bool(false),
            InputKind::Text => Value::Text("".into()),
            _ => unreachable!("checked field payload"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sample {
    shape: Shape,
    values: Vec<Option<Value>>,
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
        let (record, fields) = if arguments.is_empty() {
            let item = program.types.iter().find(|t| t.name == *name)?;
            if !item.type_parameters.is_empty() || !item.invariants().is_empty() {
                return None;
            }
            let TypeDeclarationKind::Record { fields } = &item.kind else {
                return None;
            };
            if !(1..=MAX_FIELDS).contains(&fields.len()) {
                return None;
            }
            let fields = fields
                .iter()
                .map(|field| Field::select(&field.name, &field.ty))
                .collect::<Option<Vec<_>>>()?;
            (Some(Arc::from(name.as_str())), fields)
        } else {
            (None, vec![Field::select("", &param.ty)?])
        };
        let mode = if fields.iter().any(|field| field.kind == InputKind::Text) {
            ParamMode::Own
        } else {
            ParamMode::Value
        };
        // The helper calls f by its source name. Its parameters and locals
        // must never hide that name, even if it looks compiler-generated.
        let prefix = if f.name.starts_with("spx_") {
            "input_"
        } else {
            "spx_"
        };
        (param.mode == mode).then(|| Self {
            prefix,
            record,
            fields: fields.into(),
        })
    }

    fn construct(&self, values: impl IntoIterator<Item = String>) -> String {
        let mut values = values.into_iter();
        match &self.record {
            Some(name) => {
                let entries = self
                    .fields
                    .iter()
                    .zip(values)
                    .map(|(field, value)| format!("{}: {value}", field.name))
                    .collect::<Vec<_>>();
                format!("{name} {{ {} }}", entries.join(", "))
            }
            None => values.next().expect("single option"),
        }
    }

    fn single_option(&self) -> Option<&Field> {
        match self.fields.as_ref() {
            [field] if field.optional => Some(field),
            _ => None,
        }
    }

    fn present(&self, i: usize) -> String {
        format!("{}present_{i}", self.prefix)
    }

    fn payload(&self, i: usize) -> String {
        format!("{}value_{i}", self.prefix)
    }

    pub(super) fn caller(&self, name: &str, id: &str, helper: &str) -> String {
        // Keep the original single-option caller and its evaluation budget.
        if let Some(field) = self.single_option() {
            let ty = field.ty();
            let present = self.present(0);
            let payload = self.payload(0);
            let some = self.construct([format!("Option<{ty}>::Some {{ value: {payload} }}")]);
            let none = self.construct([format!("Option<{ty}>::None {{}}")]);
            return format!(
                "\n@id(\"{id}\")\nfn {helper}({present}: bool, {payload}: {ty}) -> i64 {{\n    let semaprax_property_result = if {present} {{ {name}({some}) }} else {{ {name}({none}) }};\n    0\n}}\n"
            );
        }
        // Bind each branch independently. Enumerating all presence combinations
        // in generated source would produce exponentially many calls.
        let mut params = Vec::new();
        let mut bindings = String::new();
        let input = self.construct(self.fields.iter().enumerate().map(|(i, field)| {
            let ty = field.ty();
            let payload = self.payload(i);
            if !field.optional {
                params.push(format!("{payload}: {ty}"));
                return payload;
            }
            let present = self.present(i);
            params.push(format!("{present}: bool"));
            params.push(format!("{payload}: {ty}"));
            let local = format!("{}field_{i}", self.prefix);
            bindings.push_str(&format!(
                "    let {local} = if {present} {{ Option<{ty}>::Some {{ value: {payload} }} }} else {{ Option<{ty}>::None {{}} }};\n"
            ));
            local
        }));
        format!("\n@id(\"{id}\")\nfn {helper}({}) -> i64 {{\n{bindings}    let semaprax_property_result = {name}({input});\n    0\n}}\n", params.join(", "))
    }

    /// One digit per field. Presence and value are a single ternary digit
    /// so None has no duplicate representations. At most 3^8 rows.
    pub(super) fn boolean_product(&self) -> Option<(usize, impl Fn(usize) -> Value + '_)> {
        if self
            .fields
            .iter()
            .any(|field| field.kind != InputKind::Bool)
        {
            return None;
        }
        let radix = |field: &Field| if field.optional { 3usize } else { 2 };
        let size = self.fields.iter().map(radix).product::<usize>();
        Some((size, move |mut rank| {
            debug_assert!(rank < size);
            let mut values = Vec::with_capacity(self.fields.len());
            for field in self.fields.iter().rev() {
                let base = radix(field);
                let digit = rank % base;
                rank /= base;
                values.push(if field.optional && digit == 0 {
                    None
                } else {
                    Some(Value::Bool(digit == base - 1))
                });
            }
            values.reverse();
            Value::Optional(Box::new(Sample {
                shape: self.clone(),
                values,
            }))
        }))
    }

    pub(super) fn sample(&self, stream: &mut u64, index: usize) -> Value {
        let values = if let Some(field) = self.single_option() {
            vec![index
                .checked_sub(1)
                .map(|i| input_value(field.kind, stream, i))]
        } else {
            self.record_values(stream, index)
        };
        Value::Optional(Box::new(Sample {
            shape: self.clone(),
            values,
        }))
    }

    fn record_values(&self, stream: &mut u64, index: usize) -> Vec<Option<Value>> {
        let count = self.fields.iter().filter(|f| f.optional).count();
        let prefix = match count {
            0 => 1,
            1 => 2,
            _ => 2 + count,
        };
        let presence = match index {
            0 => 0,
            1 => u64::MAX,
            i if i < prefix => 1 << (i - 2),
            _ => splitmix64(stream),
        };
        let mut bit = 0;
        self.fields
            .iter()
            .enumerate()
            .map(|(position, field)| {
                if field.optional {
                    let absent = presence & (1 << bit) == 0;
                    bit += 1;
                    if absent {
                        return None;
                    }
                }
                if index < prefix {
                    return Some(field.initial());
                }
                // Stagger the lattice so adjacent fields of one type differ.
                Some(input_value(
                    field.kind,
                    stream,
                    index - prefix + position + 1,
                ))
            })
            .collect()
    }
}

impl Sample {
    pub(super) fn render(&self) -> String {
        self.shape.construct(
            self.shape
                .fields
                .iter()
                .zip(&self.values)
                .map(|(field, value)| {
                    let Some(value) = value else {
                        return "None".to_owned();
                    };
                    // Use a source literal even for NUL, which JSON escapes differently.
                    let text = match value {
                        Value::Text(text) => format::canonical_string(text),
                        value => value.render(),
                    };
                    if field.optional {
                        format!("Some({text})")
                    } else {
                        text
                    }
                }),
        )
    }

    pub(super) fn arguments(&self) -> Environment {
        let mut args = Vec::new();
        for (i, (field, value)) in self.shape.fields.iter().zip(&self.values).enumerate() {
            if field.optional {
                args.push((self.shape.present(i), Value::Bool(value.is_some())));
            }
            // The absent branch ignores this typed placeholder.
            args.push((
                self.shape.payload(i),
                value.clone().unwrap_or_else(|| field.initial()),
            ));
        }
        args
    }
}
