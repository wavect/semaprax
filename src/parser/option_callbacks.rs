//! Closed, static Option adapters. Template admission is structural and does
//! not depend on the spelling, module or ID of a library function. Only
//! direct, ordinary checked functions reach the execution backends.
use super::{fresh_names, shadows, walk, walk_function};
use crate::ast::{
    Expr, ExprKind, Function, MatchMode, MatchPattern, ParamMode, Program, Span, Type,
};
use crate::diagnostic::Diagnostic;
use crate::source_verify::{is_scalar_source_type as scalar, valid_local_name};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum Adapter {
    Map,
    FlatMap,
    Filter,
}

fn payload(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Named { name, arguments } if name == "Option" && arguments.len() == 1 => {
            Some(&arguments[0])
        }
        _ => None,
    }
}

fn variable(e: &Expr, expected: &str) -> bool {
    matches!(&e.kind,ExprKind::Var(v) if v==expected)
}

fn tail(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        ExprKind::Block { statements, tail } if statements.is_empty() => Some(tail),
        _ => None,
    }
}

fn constructor<'a>(
    e: &'a Expr,
    parameter: &Type,
    case: &str,
) -> Option<&'a [crate::ast::FieldInitializer]> {
    match &e.kind {
        ExprKind::ConstructVariant {
            type_name,
            type_arguments,
            case_name,
            fields,
            ..
        } if type_name == "Option"
            && type_arguments.as_slice() == std::slice::from_ref(parameter)
            && case_name == case =>
        {
            Some(fields)
        }
        _ => None,
    }
}

// Exhaust the syntax, including both patterns, even when there are no
// instantiations. No body, guard, effect, clause or extra statement may be
// discarded by specialization.
fn adapter(f: &Function) -> Option<Adapter> {
    let [input, callback] = f.params.as_slice() else {
        return None;
    };
    if !matches!(f.type_parameters.len(), 1 | 2)
        || f.protocol_bound().is_some()
        || !f.effects.is_empty()
        || f.follows.is_some()
        || f.yields.is_some()
        || !f.requires.is_empty()
        || !f.ensures.is_empty()
        || input.mode != ParamMode::Value
        || callback.mode != ParamMode::Value
    {
        return None;
    }
    let Type::Function { parameters, result } = &callback.ty else {
        return None;
    };
    let from = payload(&input.ty)?;
    let to = payload(&f.return_type)?;
    let letter = |ty: &Type, i: usize| matches!(ty,Type::Named{name,arguments} if arguments.is_empty() && *name==f.type_parameters[i].name);
    let last = f.type_parameters.len() - 1;
    if !letter(from, 0)
        || !letter(to, last)
        || (last == 1 && from == to)
        || parameters.as_slice() != std::slice::from_ref(from)
    {
        return None;
    }
    let ExprKind::Match {
        mode: MatchMode::Value,
        scrutinee,
        arms,
    } = &tail(&f.body)?.kind
    else {
        return None;
    };
    if !variable(scrutinee, &input.name)
        || arms.len() != 2
        || arms.iter().any(|a| a.guard.is_some())
    {
        return None;
    }
    let mut arm = None;
    let mut empty = false;
    for a in arms {
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = &a.pattern
        else {
            return None;
        };
        if type_name != "Option" {
            return None;
        }
        match (case_name.as_str(), fields.as_slice()) {
            ("Some", [field]) if field.name == "value" => arm = Some((&a.value, &field.binding)),
            ("None", []) => empty = constructor(&a.value, to, "None")?.is_empty(),
            _ => return None,
        }
    }
    let (body, item) = arm?;
    let names = [&input.name, &callback.name, item];
    if !empty
        || names
            .iter()
            .any(|n| !valid_local_name(n) || n.as_str() == "result")
        || item == &callback.name
        || item == &input.name
        || input.name == callback.name
    {
        return None;
    }
    let invokes = |e: &Expr| matches!(&e.kind, ExprKind::Call{name,type_arguments,args} if name==&callback.name && type_arguments.is_empty() && matches!(args.as_slice(),[arg] if variable(arg,item)));
    let some = |e: &Expr, check: &dyn Fn(&Expr) -> bool| matches!(constructor(e,to,"Some"),Some([field]) if field.name=="value" && check(&field.value));
    if last == 1 && result.as_ref() == to && some(body, &invokes) {
        return Some(Adapter::Map);
    }
    if last == 1 && result.as_ref() == &f.return_type && invokes(body) {
        return Some(Adapter::FlatMap);
    }
    if last == 0 && **result == Type::Bool {
        if let ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } = &body.kind
        {
            if invokes(condition)
                && some(tail(then_branch)?, &|e| variable(e, item))
                && constructor(tail(else_branch)?, to, "None")?.is_empty()
            {
                return Some(Adapter::Filter);
            }
        }
    }
    None
}

fn fail(program: &Program, span: Span, reason: impl Into<String>) -> Diagnostic {
    Diagnostic::error("SPX-T287", reason, span).at_path(&program.path)
}

fn arguments(kind: Adapter, target: &Function) -> Option<Vec<Type>> {
    let [arg] = target.params.as_slice() else {
        return None;
    };
    if !target.explicit_id
        || !crate::static_protocol::valid_binding_id(&target.stable_id)
        || target.name == "main"
        || !target.type_parameters.is_empty()
        || !target.effects.is_empty()
        || target.follows.is_some()
        || target.yields.is_some()
        || arg.mode != ParamMode::Value
        || !scalar(&arg.ty)
    {
        return None;
    }
    let mut args = vec![arg.ty.clone()];
    match kind {
        Adapter::Map if scalar(&target.return_type) => args.push(target.return_type.clone()),
        Adapter::FlatMap => args.push(
            payload(&target.return_type)
                .filter(|ty| scalar(ty))?
                .clone(),
        ),
        Adapter::Filter if target.return_type == Type::Bool => (),
        _ => return None,
    }
    Some(args)
}

pub(super) fn present(program: &Program) -> bool {
    program.functions.iter().any(|f| adapter(f).is_some())
}

/// Only a local, unambiguous callback can give the parser a payload type.
/// Project resolution later verifies the import and specialization checks
/// the actual template, target, type arguments and every call site.
pub(in crate::parser) struct Hints {
    adapters: BTreeMap<String, Adapter>,
    callbacks: BTreeMap<String, Option<FunctionSignature>>,
}

struct FunctionSignature {
    input: Type,
    map: bool,
    flat_map: bool,
    filter: bool,
}

impl Hints {
    pub(in crate::parser) fn new(program: &Program) -> Self {
        let mut adapters = BTreeMap::new();
        for import in &program.module_uses {
            if import.kind != crate::ast::ModuleUseKind::Function
                || import.target_module != "std.option"
            {
                continue;
            }
            let kind = match import.persistent_id.as_str() {
                "std.option.map" => Adapter::Map,
                "std.option.flat_map" => Adapter::FlatMap,
                "std.option.filter" => Adapter::Filter,
                _ => continue,
            };
            adapters.insert(import.alias.clone(), kind);
        }
        for f in &program.functions {
            if let Some(kind) = adapter(f) {
                adapters.insert(f.name.clone(), kind);
            }
        }
        let mut callbacks = BTreeMap::new();
        if !adapters.is_empty() {
            for f in &program.functions {
                let signature =
                    f.params
                        .first()
                        .filter(|arg| scalar(&arg.ty))
                        .map(|arg| FunctionSignature {
                            input: arg.ty.clone(),
                            map: arguments(Adapter::Map, f).is_some(),
                            flat_map: arguments(Adapter::FlatMap, f).is_some(),
                            filter: arguments(Adapter::Filter, f).is_some(),
                        });
                callbacks
                    .entry(f.name.clone())
                    .and_modify(|v| *v = None)
                    .or_insert(signature);
            }
        }
        Self {
            adapters,
            callbacks,
        }
    }

    pub(in crate::parser) fn expected(&self, name: &str, callback: &str) -> Option<Type> {
        let kind = self.adapters.get(name)?;
        let signature = self.callbacks.get(callback)?.as_ref()?;
        let matches = match kind {
            Adapter::Map => signature.map,
            Adapter::FlatMap => signature.flat_map,
            Adapter::Filter => signature.filter,
        };
        matches.then(|| Type::Named {
            name: "Option".into(),
            arguments: vec![signature.input.clone()],
        })
    }
}

fn specialize(
    program: &Program,
    template: &Function,
    target: &Function,
    types: &[Type],
    name: String,
) -> Result<Function, Diagnostic> {
    let mut instance = crate::source_verify::validation_specialize_function(template, types)
        .ok_or_else(|| fail(program, template.span, "invalid Option substitution"))?;
    let param = instance.params.remove(1);
    instance.name = name;
    instance.stable_id = format!("{}#option[{}]", template.stable_id, target.stable_id);
    let collision = || {
        fail(
            program,
            template.span,
            "an Option adapter binding hides its callback target",
        )
    };
    if instance.params[0].name == target.name {
        return Err(collision());
    }
    walk(&mut instance.body, &mut |e| {
        if shadows(e, &mut |s| s == target.name) {
            return Err(collision());
        }
        if let ExprKind::Call { name, .. } = &mut e.kind {
            if *name == param.name {
                name.clone_from(&target.name)
            }
        }
        Ok(())
    })?;
    Ok(instance)
}

pub(super) fn lower(
    program: &Program,
    rows: &mut Vec<serde_json::Value>,
) -> Result<Option<Program>, Diagnostic> {
    if !present(program) {
        return Ok(None);
    }
    let mut templates = BTreeMap::new();
    let mut functions = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut record = |id: &str| {
        if ids.insert(id.to_owned()) {
            Ok(())
        } else {
            Err(fail(
                program,
                program.functions[0].name_span,
                format!("duplicate declaration identity `{id}` in Option program"),
            ))
        }
    };
    crate::static_protocol::visit_declaration_ids(program, &mut record)?;
    for item in &program.agents {
        record(&item.stable_id)?;
    }
    for item in &program.session_protocols {
        record(&item.stable_id)?;
    }
    for item in &program.implementations {
        record(&item.stable_id)?;
    }
    for f in &program.functions {
        if functions.insert(f.name.as_str(), f).is_some() {
            return Err(fail(
                program,
                f.name_span,
                "ambiguous function name or identity in Option program",
            ));
        }
        if let Some(kind) = adapter(f) {
            crate::source_verify::check_bound_name(program, f)?;
            if f.name == "main"
                || !f.explicit_id
                || !crate::static_protocol::valid_binding_id(&f.stable_id)
                || f.stable_id.starts_with("semaprax.")
            {
                return Err(fail(
                    program,
                    f.name_span,
                    "Option adapters require an explicit local @id and cannot be main",
                ));
            }
            templates.insert(f.name.as_str(), (kind, f));
        }
    }
    let mut lowered = program.clone();
    lowered
        .functions
        .retain(|f| !templates.contains_key(f.name.as_str()));
    let mut private = fresh_names(program);
    let mut instances = BTreeMap::new();
    let mut bytes = 0usize;
    for f in &mut lowered.functions {
        let mut bindings: BTreeSet<_> = f.params.iter().map(|p| p.name.clone()).collect();
        walk_function(f, &mut |e| {
            shadows(e, &mut |s| {
                bindings.insert(s.to_owned());
                false
            });
            Ok(())
        })?;
        walk_function(f, &mut |e| {
            let ExprKind::Call {
                name,
                type_arguments,
                args,
            } = &mut e.kind
            else {
                return Ok(());
            };
            let Some(&(kind, template)) = templates.get(name.as_str()) else {
                return Ok(());
            };
            let bad = || {
                fail(
                    program,
                    e.span,
                    format!(
                        "{} requires a named pure @id callback with matching Copy scalar types",
                        template.name
                    ),
                )
            };
            let [_, callback] = args.as_slice() else {
                return Err(bad());
            };
            let ExprKind::Var(target) = &callback.kind else {
                return Err(bad());
            };
            if bindings.contains(target) || bindings.contains(name.as_str()) {
                return Err(bad());
            }
            let target = *functions.get(target.as_str()).ok_or_else(bad)?;
            let types = arguments(kind, target).ok_or_else(bad)?;
            if !type_arguments.is_empty() && *type_arguments != types {
                return Err(bad());
            }
            let key = (&template.stable_id, &target.stable_id);
            if let std::collections::btree_map::Entry::Vacant(slot) = instances.entry(key) {
                bytes = bytes
                    .saturating_add(template.span.end.saturating_sub(template.span.start).max(1));
                if rows.len() >= 64 || bytes > 1024 * 1024 {
                    return Err(fail(
                        program,
                        e.span,
                        "Option instances exceed 64 functions or 1 MiB of function source",
                    ));
                }
                let instance = specialize(
                    program,
                    template,
                    target,
                    &types,
                    private.next().expect("bounded Option instances"),
                )?;
                rows.push(serde_json::json!({"template_id":template.stable_id,"callback_id":target.stable_id,
                    "instance_id":instance.stable_id,"type_arguments":types.iter().map(ToString::to_string).collect::<Vec<_>>()}));
                slot.insert(instance);
            }
            name.clone_from(&instances[&key].name);
            type_arguments.clear();
            args.pop();
            Ok(())
        })?;
    }
    lowered.functions.extend(instances.into_values());
    Ok(Some(lowered))
}
