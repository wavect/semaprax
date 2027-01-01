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
    fields: Arc<[Field]>,
    tree: Option<Arc<Tree>>,
    prefix: &'static str,
    position: usize,
    extras: Vec<(usize, String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tree {
    Leaf(usize),
    Variant {
        name: String,
        selector: usize,
        cases: Vec<(String, Vec<(String, Tree)>)>,
    },
    Record {
        name: String,
        fields: Vec<(String, Tree)>,
        tuple: bool,
    },
}

impl Tree {
    fn render(&self, values: &[String], authored: bool) -> String {
        match self {
            Self::Leaf(index) => values[*index].clone(),
            Self::Variant {
                name,
                selector,
                cases,
            } => {
                let case = |(case, fields): &(String, Vec<(String, Tree)>)| {
                    if fields.is_empty() {
                        return format!("{name}::{case}");
                    }
                    let fields = fields
                        .iter()
                        .map(|(field, tree)| format!("{field}: {}", tree.render(values, authored)))
                        .collect::<Vec<_>>();
                    format!("{name}::{case} {{ {} }}", fields.join(", "))
                };
                if authored {
                    let index = values[*selector].parse::<usize>().unwrap_or(usize::MAX);
                    return case(&cases[index.min(cases.len() - 1)]);
                }
                let mut expression = case(cases.last().expect("nonempty variant"));
                for (index, item) in cases.iter().enumerate().rev().skip(1) {
                    expression = format!(
                        "if {} == {index} {{ {} }} else {{ {expression} }}",
                        values[*selector],
                        case(item)
                    );
                }
                expression
            }
            Self::Record {
                name,
                fields,
                tuple,
            } => {
                if authored && *tuple {
                    return format!(
                        "({})",
                        fields
                            .iter()
                            .map(|(_, value)| value.render(values, true))
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                let members = fields
                    .iter()
                    .map(|(field, value)| format!("{field}: {}", value.render(values, authored)))
                    .collect::<Vec<_>>();
                format!("{name} {{ {} }}", members.join(", "))
            }
        }
    }
}

fn shape_tree(
    program: &Program,
    ty: &Type,
    fields: &mut Vec<Field>,
    stack: &mut Vec<String>,
    nodes: &mut usize,
) -> Option<Tree> {
    *nodes = nodes.checked_add(1)?;
    if *nodes > 16 {
        return None;
    }
    if let Some(field) = Field::select("", ty) {
        if fields.len() == MAX_FIELDS {
            return None;
        }
        let index = fields.len();
        fields.push(field);
        return Some(Tree::Leaf(index));
    }
    if stack.len() >= 4 {
        return None;
    }
    let Type::Named { name, arguments } = ty else {
        return None;
    };
    if name == "Result" {
        let [ok, err] = arguments.as_slice() else {
            return None;
        };
        if fields.len() == MAX_FIELDS {
            return None;
        }
        let selector = fields.len();
        fields.push(Field {
            name: String::new(),
            kind: InputKind::Int,
            optional: false,
            choices: 2,
        });
        let ok = shape_tree(program, ok, fields, stack, nodes)?;
        let err = shape_tree(program, err, fields, stack, nodes)?;
        return Some(Tree::Variant {
            name: ty.to_string(),
            selector,
            cases: vec![
                ("Ok".into(), vec![("value".into(), ok)]),
                ("Err".into(), vec![("error".into(), err)]),
            ],
        });
    }
    if !arguments.is_empty() {
        return None;
    }
    let item = program.types.iter().find(|item| item.name == *name)?;
    if !item.type_parameters.is_empty() || !item.invariants().is_empty() {
        return None;
    }
    stack.push(name.clone());
    let result = match &item.kind {
        TypeDeclarationKind::Record { fields: members } if !members.is_empty() => {
            let children = members
                .iter()
                .map(|member| {
                    Some((
                        member.name.clone(),
                        shape_tree(program, &member.ty, fields, stack, nodes)?,
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            Tree::Record {
                name: name.clone(),
                fields: children,
                tuple: item.span.start == item.span.end && name.starts_with("Tuple"),
            }
        }
        TypeDeclarationKind::Variant { cases } if !cases.is_empty() && cases.len() <= 8 => {
            if fields.len() == MAX_FIELDS {
                return None;
            }
            let selector = fields.len();
            fields.push(Field {
                name: String::new(),
                kind: InputKind::Int,
                optional: false,
                choices: cases.len(),
            });
            let cases = cases
                .iter()
                .filter(|case| {
                    stack.len() < 3
                        || !case.fields.iter().any(|field| match &field.ty {
                            Type::Named { name, arguments } => {
                                arguments.is_empty() && stack.contains(name)
                            }
                            _ => false,
                        })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|case| {
                    let payload = case
                        .fields
                        .iter()
                        .map(|member| {
                            Some((
                                member.name.clone(),
                                shape_tree(program, &member.ty, fields, stack, nodes)?,
                            ))
                        })
                        .collect::<Option<Vec<_>>>()?;
                    Some((case.name.clone(), payload))
                })
                .collect::<Option<Vec<_>>>()?;
            if cases.is_empty() {
                return None;
            }
            fields[selector].choices = cases.len();
            Tree::Variant {
                name: name.clone(),
                selector,
                cases,
            }
        }
        _ => return None,
    };
    stack.pop();
    Some(result)
}

#[derive(Clone, Debug, PartialEq)]
struct Field {
    name: String,
    kind: InputKind,
    optional: bool,
    choices: usize,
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
            choices: 0,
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
        let mut aggregates = f
            .params
            .iter()
            .enumerate()
            .filter(|(_, param)| matches!(param.ty, Type::Named { .. }));
        let (position, param) = aggregates.next()?;
        if aggregates.next().is_some() || f.params.len() > 8 {
            return None;
        }
        let extras: Vec<_> = f
            .params
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != position)
            .map(|(index, param)| {
                (param.mode == ParamMode::Value && is_admitted_scalar(&param.ty)).then(|| {
                    (
                        index,
                        param.name.clone(),
                        scalar_type_text(&param.ty).to_owned(),
                    )
                })
            })
            .collect::<Option<_>>()?;
        if f.is_law()
            || !f.type_parameters.is_empty()
            || !f.effects.is_empty()
            || !is_admitted_scalar(&f.return_type)
        {
            return None;
        }
        let Type::Named { name, .. } = &param.ty else {
            return None;
        };
        let (fields, tree) = if name == "Option" {
            (vec![Field::select("", &param.ty)?], None)
        } else {
            let mut fields = Vec::new();
            let tree = shape_tree(program, &param.ty, &mut fields, &mut Vec::new(), &mut 0)?;
            (fields, Some(Arc::new(tree)))
        };
        let mode = if fields.iter().any(|field| field.kind == InputKind::Text) {
            ParamMode::Own
        } else {
            ParamMode::Value
        };
        // The helper calls f by its source name. Its parameters and locals
        // must never hide that name, even if it looks compiler-generated.
        let prefix = if f.name.starts_with("spx_")
            || extras.iter().any(|(_, name, _)| name.starts_with("spx_"))
        {
            "input_"
        } else {
            "spx_"
        };
        if fields.len() + fields.iter().filter(|field| field.optional).count() + extras.len() > 16
            || extras.iter().any(|(_, name, _)| {
                name.starts_with(prefix) || name == &f.name || name == "semaprax_property_result"
            })
        {
            return None;
        }
        (param.mode == mode).then(|| Self {
            prefix,
            position,
            extras,
            fields: fields.into(),
            tree,
        })
    }

    fn construct(&self, values: impl IntoIterator<Item = String>) -> String {
        let values: Vec<String> = values.into_iter().collect();
        match &self.tree {
            Some(tree) => tree.render(&values, false),
            None => values.into_iter().next().expect("single option"),
        }
    }

    pub(super) fn position(&self) -> usize {
        self.position
    }

    fn single_option(&self) -> Option<&Field> {
        if !self.extras.is_empty() {
            return None;
        }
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
        params.extend(
            self.extras
                .iter()
                .map(|(_, name, ty)| format!("{name}: {ty}")),
        );
        let mut args = self
            .extras
            .iter()
            .map(|(index, name, _)| (*index, name.clone()))
            .collect::<Vec<_>>();
        args.push((self.position, input));
        args.sort_by_key(|(index, _)| *index);
        let args = args
            .into_iter()
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
            .join(", ");
        format!("\n@id(\"{id}\")\nfn {helper}({}) -> i64 {{\n{bindings}    let semaprax_property_result = {name}({args});\n    0\n}}\n", params.join(", "))
    }

    /// One digit per field. Presence and value are a single ternary digit
    /// so None has no duplicate representations. At most 3^8 rows.
    pub(super) fn boolean_product(&self) -> Option<(usize, impl Fn(usize) -> Value + '_)> {
        if !self.extras.is_empty()
            || self.fields.iter().any(|field| field.choices != 0)
            || self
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
        // Mixed-radix digits let a nested case vary independently of the
        // parent tag. Lockstep cycling would miss some reachable cases.
        let mut tags = index;
        self.fields
            .iter()
            .enumerate()
            .map(|(position, field)| {
                if field.choices != 0 {
                    let choice = tags % field.choices;
                    tags /= field.choices;
                    return Some(Value::Int(choice as i64));
                }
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
    pub(super) fn components(&self) -> usize {
        self.values.len()
    }

    pub(super) fn without(&self, index: usize) -> Option<Value> {
        if !self.shape.fields[index].optional || self.values[index].is_none() {
            return None;
        }
        let mut next = self.clone();
        next.values[index] = None;
        Some(Value::Optional(Box::new(next)))
    }

    pub(super) fn smaller(&self, index: usize, bit: u32) -> Option<Value> {
        let value = witness::smaller(self.values[index].as_ref()?, bit)?;
        let mut next = self.clone();
        next.values[index] = Some(value);
        Some(Value::Optional(Box::new(next)))
    }

    pub(super) fn render(&self) -> String {
        let values = self
            .shape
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
            })
            .collect::<Vec<_>>();
        match &self.shape.tree {
            Some(tree) => tree.render(&values, true),
            None => values.into_iter().next().expect("single option"),
        }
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
