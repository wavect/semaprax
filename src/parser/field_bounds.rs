//! Single-file generic functions over records with required fields (#3888).
//! `fn f<T: has amount: i64>(item: T)` is a template. Each record type that a
//! call names gets a private concrete function, which the ordinary verifier,
//! HIR and backends check with that record's identity, ownership and layout.
use super::{error, fresh_names, names, receiver, shadows, walk_function};
use crate::ast::{
    Expr, ExprKind, FieldDeclaration, FieldRequirement, Function, ParamMode, Program, Span,
    Statement, Type, TypeDeclaration, TypeDeclarationKind,
};
use crate::diagnostic::Diagnostic;
use crate::parser::inferred::each_child;
use crate::source_verify::is_scalar_source_type as scalar;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const MAX_INSTANCES: usize = 256;
const MAX_BYTES: usize = 1024 * 1024;

struct Instance<'a> {
    name: String,
    record: &'a TypeDeclaration,
}

struct Lowering<'a> {
    program: &'a Program,
    templates: BTreeMap<&'a str, &'a Function>,
    /// (template name, record name) -> the concrete function.
    instances: BTreeMap<(&'a str, &'a str), Instance<'a>>,
    pending: VecDeque<Function>,
    private: Box<dyn Iterator<Item = String>>,
    bytes: usize,
}

pub(super) fn lower(
    program: &Program,
    rows: &mut Vec<serde_json::Value>,
) -> Result<Option<Program>, Diagnostic> {
    if program.functions.iter().all(|f| f.field_bound().is_none()) {
        return Ok(None);
    }
    let mut lowering = Lowering {
        program,
        templates: BTreeMap::new(),
        instances: BTreeMap::new(),
        pending: VecDeque::new(),
        private: Box::new(fresh_names(program)),
        bytes: 0,
    };
    for function in &program.functions {
        if let Some(fields) = function.field_bound() {
            check_template(program, function, fields)?;
            lowering.templates.insert(function.name.as_str(), function);
        }
    }

    let mut lowered = program.clone();
    lowered.functions.retain(|f| f.field_bound().is_none());
    for function in &mut lowered.functions {
        walk_function(function, &mut |value| lowering.bind_call(value))?;
    }
    lowering.drain(&mut lowered.functions)?;
    // An unused template still needs a body that the ordinary verifier checks.
    for function in &program.functions {
        let Some(fields) = function.field_bound() else {
            continue;
        };
        if lowering.uses(function).next().is_none() {
            let record = witness(program, function, fields)?;
            lowering.instance(function, record, function.name_span)?;
            lowering.drain(&mut lowered.functions)?;
        }
    }
    for function in &program.functions {
        if let Some(fields) = function.field_bound() {
            rows.push(lowering.row(function, fields));
        }
    }
    Ok(Some(lowered))
}

impl<'a> Lowering<'a> {
    fn uses<'b>(&'b self, function: &'b Function) -> impl Iterator<Item = &'b Instance<'a>> + 'b {
        self.instances
            .iter()
            .filter(move |((template, _), _)| *template == function.name)
            .map(|(_, instance)| instance)
    }

    /// A concrete body may call another template, or itself, with a record.
    fn drain(&mut self, done: &mut Vec<Function>) -> Result<(), Diagnostic> {
        while let Some(mut function) = self.pending.pop_front() {
            walk_function(&mut function, &mut |value| self.bind_call(value))?;
            done.push(function);
        }
        Ok(())
    }

    fn bind_call(&mut self, value: &mut Expr) -> Result<(), Diagnostic> {
        let program = self.program;
        let span = value.span;
        let ExprKind::Call {
            name,
            type_arguments,
            ..
        } = &mut value.kind
        else {
            return Ok(());
        };
        let Some(function) = self.templates.get(name.as_str()).copied() else {
            return Ok(());
        };
        let [argument] = type_arguments.as_slice() else {
            return Err(error(
                program,
                span,
                format!("supply one record type for `{name}`, as in `{name}<Record>(value)`"),
            ));
        };
        let record = match argument {
            Type::Named { name, arguments } if arguments.is_empty() => {
                program.types.iter().find(|item| item.name == *name)
            }
            _ => None,
        };
        let Some(record) = record else {
            return Err(error(
                program,
                span,
                format!("`{argument}` is not a local record with the fields `{name}` requires"),
            ));
        };
        *name = self.instance(function, record, span)?;
        type_arguments.clear();
        Ok(())
    }

    fn instance(
        &mut self,
        function: &'a Function,
        record: &'a TypeDeclaration,
        span: Span,
    ) -> Result<String, Diagnostic> {
        let key = (function.name.as_str(), record.name.as_str());
        if let Some(known) = self.instances.get(&key) {
            return Ok(known.name.clone());
        }
        let fields = function.field_bound().unwrap_or_default();
        satisfies(function, record, fields).map_err(|reason| error(self.program, span, reason))?;
        // Bound the expanded source. A synthetic span counts as one byte.
        self.bytes = self
            .bytes
            .saturating_add(function.span.end.saturating_sub(function.span.start).max(1));
        if self.instances.len() >= MAX_INSTANCES || self.bytes > MAX_BYTES {
            return Err(Diagnostic::error(
                "SPX-Q109",
                "field specializations exceed 256 functions or 1 MiB of function source",
                function.name_span,
            )
            .at_path(&self.program.path));
        }
        let parameter = &function.type_parameters[0].name;
        let mut concrete = function.clone();
        concrete.type_parameters.clear();
        concrete.follows = None;
        concrete.stable_id = instance_id(function, record);
        concrete.name = self
            .private
            .next()
            .expect("bounded specialization inventory");
        for param in &mut concrete.params {
            if names(&param.ty, parameter) {
                param.ty = Type::Named {
                    name: record.name.clone(),
                    arguments: Vec::new(),
                };
            }
        }
        let name = concrete.name.clone();
        self.instances.insert(
            key,
            Instance {
                name: name.clone(),
                record,
            },
        );
        self.pending.push_back(concrete);
        Ok(name)
    }

    fn row(&self, function: &Function, fields: &[FieldRequirement]) -> serde_json::Value {
        let mut instances: Vec<_> = self.uses(function).map(|item| item.record).collect();
        instances.sort_by(|a, b| a.stable_id.cmp(&b.stable_id));
        let instances: Vec<_> = instances
            .into_iter()
            .map(|record| {
                let bound: Vec<_> = fields
                    .iter()
                    .filter_map(|field| declared(record, &field.name))
                    .map(|field| serde_json::json!({"name": field.name, "field": field.stable_id}))
                    .collect();
                serde_json::json!({
                    "receiver": record.stable_id,
                    "function": instance_id(function, record),
                    "fields": bound,
                })
            })
            .collect();
        let required: Vec<_> = fields
            .iter()
            .map(|field| serde_json::json!({"name": field.name, "type": field.ty.to_string()}))
            .collect();
        serde_json::json!({
            "function": function.stable_id,
            "parameter": function.type_parameters[0].name,
            "fields": required,
            "instances": instances,
        })
    }
}

/// The identity names both declarations, never a display name or call order.
fn instance_id(function: &Function, record: &TypeDeclaration) -> String {
    format!("{}#fields[{}]", function.stable_id, record.stable_id)
}

fn record_fields(record: &TypeDeclaration) -> Option<&[FieldDeclaration]> {
    match &record.kind {
        TypeDeclarationKind::Record { fields } => Some(fields),
        _ => None,
    }
}

fn declared<'a>(record: &'a TypeDeclaration, name: &str) -> Option<&'a FieldDeclaration> {
    record_fields(record)?
        .iter()
        .find(|field| field.name == name)
}

/// The constraint compares field names and exact types. A nominal field type
/// is a name of this file, so two declarations never stand for each other.
fn satisfies(
    function: &Function,
    record: &TypeDeclaration,
    fields: &[FieldRequirement],
) -> Result<(), String> {
    let (ty, template) = (&record.name, &function.name);
    if record_fields(record).is_none()
        || !record.type_parameters.is_empty()
        || !record.explicit_id
        || !crate::static_protocol::valid_binding_id(&record.stable_id)
    {
        return Err(format!(
            "`{template}` needs a record without type parameters and with an explicit identity, not `{ty}`"
        ));
    }
    for required in fields {
        let (name, expected) = (&required.name, &required.ty);
        let Some(field) = declared(record, name) else {
            return Err(format!(
                "record `{ty}` has no field `{name}: {expected}` required by `{template}`"
            ));
        };
        if !field.explicit_id {
            return Err(format!(
                "field `{ty}.{name}` is private: `{template}` can require only a field with an explicit `@id`"
            ));
        }
        if field.ty != *expected {
            return Err(format!(
                "field `{ty}.{name}` has type `{}`, but `{template}` requires `{expected}`",
                field.ty
            ));
        }
    }
    Ok(())
}

/// A record to check an unused template with. An ownership mode needs a record
/// that owns something, and a plain value one that does not.
fn witness<'a>(
    program: &'a Program,
    function: &Function,
    fields: &[FieldRequirement],
) -> Result<&'a TypeDeclaration, Diagnostic> {
    let owning = receiver(function).is_some_and(|at| function.params[at].mode != ParamMode::Value);
    let mut first = None;
    for record in &program.types {
        if satisfies(function, record, fields).is_err() {
            continue;
        }
        let plain = record_fields(record)
            .unwrap_or_default()
            .iter()
            .all(|field| scalar(&field.ty));
        if plain != owning {
            return Ok(record);
        }
        first.get_or_insert(record);
    }
    first.ok_or_else(|| {
        error(
            program,
            function.name_span,
            format!(
                "no local record has the fields that `{}` requires",
                function.name
            ),
        )
    })
}

fn check_template(
    program: &Program,
    function: &Function,
    fields: &[FieldRequirement],
) -> Result<(), Diagnostic> {
    crate::source_verify::check_bound_name(program, function)?;
    let refuse = |reason: String| error(program, function.name_span, reason);
    let name = &function.name;
    if function.type_parameters.len() != 1
        || receiver(function).is_none()
        || name == "main"
        || !function.explicit_id
        || !function.effects.is_empty()
        || function.yields.is_some()
        || !crate::static_protocol::valid_binding_id(&function.stable_id)
        || function.stable_id.starts_with("semaprax.")
    {
        return Err(refuse(format!(
            "`{name}` with required fields needs its type parameter used directly by a parameter, a local identity and no effects"
        )));
    }
    if program.functions.iter().filter(|f| f.name == *name).count() > 1 {
        return Err(refuse(format!("duplicate function `{name}`")));
    }
    // Lowering removes the template: bind its identity against the complete
    // authored declaration inventory before any declaration disappears.
    let mut occurrences = 0usize;
    crate::static_protocol::visit_ids(program, |id| {
        if id == function.stable_id {
            occurrences += 1;
        }
        Ok(())
    })?;
    occurrences += program
        .session_protocols
        .iter()
        .filter(|item| item.stable_id == function.stable_id)
        .count();
    occurrences += program
        .agents
        .iter()
        .filter(|item| item.stable_id == function.stable_id)
        .count();
    if occurrences != 1 {
        return Err(refuse(format!(
            "duplicate identity `{}`",
            function.stable_id
        )));
    }
    let parameter = &function.type_parameters[0].name;
    if contains_parameter(&function.return_type, parameter)
        || function
            .params
            .iter()
            .any(|param| !names(&param.ty, parameter) && contains_parameter(&param.ty, parameter))
        || fields
            .iter()
            .any(|field| contains_parameter(&field.ty, parameter))
    {
        return Err(refuse(format!(
            "`{name}` cannot use `{parameter}` inside another type or as its result"
        )));
    }
    if program.types.iter().any(|item| item.name == *parameter) {
        return Err(refuse(format!(
            "type parameter `{parameter}` of `{name}` has the name of a declared type"
        )));
    }
    let receivers: BTreeSet<&str> = function
        .params
        .iter()
        .filter(|param| names(&param.ty, parameter))
        .map(|param| param.name.as_str())
        .collect();
    let mut body = function.clone();
    for root in body
        .requires
        .iter_mut()
        .chain(&mut body.ensures)
        .chain(std::iter::once(&mut body.body))
    {
        check_reads(program, function, &receivers, fields, root)?;
    }
    Ok(())
}

fn contains_parameter(ty: &Type, parameter: &str) -> bool {
    match ty {
        Type::Named { name, arguments } => {
            name == parameter || arguments.iter().any(|ty| contains_parameter(ty, parameter))
        }
        Type::Function { parameters, result } => {
            parameters
                .iter()
                .any(|ty| contains_parameter(ty, parameter))
                || contains_parameter(result, parameter)
        }
        _ => false,
    }
}

fn rooted_at_receiver(value: &Expr, receivers: &BTreeSet<&str>) -> bool {
    match &value.kind {
        ExprKind::Var(name) => receivers.contains(name.as_str()),
        ExprKind::Project { base, .. } => rooted_at_receiver(base, receivers),
        _ => false,
    }
}

/// The body sees only the required fields. Otherwise it could check for one
/// record and depend on a fact that the signature does not state.
fn check_reads(
    program: &Program,
    function: &Function,
    receivers: &BTreeSet<&str>,
    fields: &[FieldRequirement],
    value: &mut Expr,
) -> Result<(), Diagnostic> {
    if shadows(value, &mut |local| receivers.contains(local)) {
        return Err(error(
            program,
            value.span,
            format!("a local binding shadows a record of `{}`", function.name),
        ));
    }
    if let ExprKind::Block { statements, .. } = &value.kind {
        if statements.iter().any(|statement| {
            matches!(statement,
            Statement::Assign { name, .. } if receivers.contains(name.as_str()))
        }) {
            return Err(error(
                program,
                value.span,
                format!(
                    "a record parameter of `{}` cannot be assigned",
                    function.name
                ),
            ));
        }
    }
    match &value.kind {
        ExprKind::Project { base, field, .. } => {
            if matches!(&base.kind, ExprKind::Project { .. }) && rooted_at_receiver(base, receivers)
            {
                return Err(error(
                    program,
                    value.span,
                    "nested projections through a required field are not admitted",
                ));
            }
            if matches!(&base.kind, ExprKind::Var(name) if receivers.contains(name.as_str())) {
                if fields.iter().any(|required| required.name == *field) {
                    return Ok(());
                }
                return Err(error(
                    program,
                    value.span,
                    format!(
                        "`{}` does not require field `{field}`; add it after `has`",
                        function.name
                    ),
                ));
            }
        }
        ExprKind::Var(name) if receivers.contains(name.as_str()) => {
            return Err(error(
                program,
                value.span,
                format!(
                    "`{name}` can only be read through a required field of `{}`",
                    function.name
                ),
            ));
        }
        _ => {}
    }
    let mut result = Ok(());
    each_child(value, &mut |child| {
        if result.is_ok() {
            result = check_reads(program, function, receivers, fields, child);
        }
    });
    result
}
