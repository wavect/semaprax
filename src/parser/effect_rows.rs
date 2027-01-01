//! Static callback effects. No effectful function pointer enters the IR.
//! The ordinary verifier checks a pure witness and each direct call instance.
use super::{fresh_names, shadows, walk, walk_function};
use crate::ast::{Expr, ExprKind, Function, LetSyntax, ParamMode, Program, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::source_verify::is_scalar_source_type as scalar;
use std::collections::{BTreeMap, BTreeSet};

#[path = "effect_choices.rs"]
mod choices;

// These two pre-existing RI-08 effects belong to declared Rust imports.
// They remain ordinary effects, subject to the usual authority checks.
fn native_callback_effect(program: &Program, effect: &str) -> bool {
    let domain = match effect {
        "callback.registry" => "semaprax.rich-callback-registry.v1",
        "callback.result" => "semaprax.callback.result.v1",
        _ => return false,
    };
    program.interfaces.iter().any(|interface| {
        interface.permits.iter().any(|permit| permit == effect)
            && interface.imports.iter().any(|import| {
                import.native_rust
                    && import.effects == [effect]
                    && matches!(&import.failure, crate::ast::ImportFailure::Status { domain_id } if domain_id == domain)
            })
    })
}

fn marker<'a>(program: &Program, f: &'a Function) -> Option<&'a str> {
    f.effects.iter().find_map(|effect| {
        let name = effect.strip_prefix("callback.")?;
        (f.params
            .iter()
            .any(|param| param.name == name && matches!(param.ty, Type::Function { .. }))
            || !native_callback_effect(program, effect))
        .then_some(name)
    })
}

pub(super) fn present(program: &Program) -> bool {
    program
        .functions
        .iter()
        .any(|f| marker(program, f).is_some())
}

fn error(program: &Program, span: Span, reason: impl Into<String>) -> Diagnostic {
    Diagnostic::error("SPX-E160", reason, span).at_path(&program.path)
}

fn ordinary(f: &Function) -> bool {
    f.explicit_id
        && crate::static_protocol::valid_binding_id(&f.stable_id)
        && f.name != "main"
        && f.type_parameters.is_empty()
        && f.yields.is_none()
        && f.follows.is_none()
        && scalar(&f.return_type)
}

fn template_slot(program: &Program, f: &Function, name: &str) -> Result<usize, Diagnostic> {
    let bad = || {
        error(program, f.name_span, format!(
        "uses {{ callback.{name} }} requires one named scalar function parameter on an ordinary @id helper and no other effects"))
    };
    let slot = f
        .params
        .iter()
        .position(|p| p.name == name)
        .ok_or_else(bad)?;
    if !ordinary(f)
        || f.effects.len() != 1
        || f.params.len() > 8
        || f.params[slot].mode != ParamMode::Value
        || !matches!(&f.params[slot].ty, Type::Function { parameters, result } if parameters.len() <= 8 && parameters.iter().all(scalar) && scalar(result))
        || f.params.iter().enumerate().any(|(i, p)| {
            i != slot
                && !match p.mode {
                    ParamMode::Value => scalar(&p.ty),
                    ParamMode::Borrow => matches!(&p.ty, Type::Named { name, arguments }
                    if name == "Vec" && matches!(arguments.as_slice(), [item] if scalar(item))),
                    _ => false,
                }
        })
    {
        return Err(bad());
    }
    Ok(slot)
}

fn validate_body(program: &Program, f: &mut Function, slot: usize) -> Result<(), Diagnostic> {
    let name = f.params[slot].name.clone();
    let mut invoked = false;
    for contract in f.requires.iter_mut().chain(&mut f.ensures) {
        walk(contract, &mut |e| {
            if matches!(&e.kind,ExprKind::Var(v)|ExprKind::Call{name:v,..} if v==&name) {
                return Err(error(
                    program,
                    e.span,
                    "a callback effect cannot occur in a contract",
                ));
            }
            Ok(())
        })?;
    }
    walk(&mut f.body, &mut |e| {
        if shadows(e, &mut |v| v == name) || matches!(&e.kind,ExprKind::Var(v) if v==&name) {
            return Err(error(
                program,
                e.span,
                "a callback effect parameter may only be invoked directly",
            ));
        }
        if matches!(&e.kind,ExprKind::Call{name:v,..} if v==&name) {
            invoked = true;
        }
        Ok(())
    })?;
    if !invoked {
        return Err(error(
            program,
            f.name_span,
            "the declared callback effect must be invoked",
        ));
    }
    Ok(())
}

fn specialize(
    program: &Program,
    template: &Function,
    slot: usize,
    target: &Function,
    name: String,
) -> Result<Function, Diagnostic> {
    let mut instance = template.clone();
    let parameter = instance.params.remove(slot);
    instance.name = name;
    instance.stable_id = format!("{}#callback[{}]", template.stable_id, target.stable_id);
    instance.effects.clone_from(&target.effects);
    let collision = |span| {
        error(
            program,
            span,
            format!("a helper binding hides callback target `{}`", target.name),
        )
    };
    if instance.params.iter().any(|p| p.name == target.name) {
        return Err(collision(template.name_span));
    }
    walk(&mut instance.body, &mut |e| {
        if shadows(e, &mut |v| v == target.name) {
            return Err(collision(e.span));
        }
        if let ExprKind::Call { name, .. } = &mut e.kind {
            if *name == parameter.name {
                name.clone_from(&target.name);
            }
        }
        Ok(())
    })?;
    Ok(instance)
}

// Count all candidate binders before erasing anything. Reject ambiguous
// shadowing even in a disjoint scope. Only outer immutable aliases qualify.
#[derive(Default)]
struct Locals {
    names: BTreeMap<String, usize>,
    aliases: BTreeMap<String, (String, usize)>,
    erased: BTreeSet<String>,
}

impl Locals {
    fn collect(f: &mut Function) -> Result<Self, Diagnostic> {
        let mut locals = Self::default();
        for p in &f.params {
            *locals.names.entry(p.name.clone()).or_default() += 1;
        }
        walk_function(f, &mut |e| {
            shadows(e, &mut |v| {
                *locals.names.entry(v.to_owned()).or_default() += 1;
                false
            });
            Ok(())
        })?;
        if let ExprKind::Block { statements, .. } = &f.body.kind {
            for s in statements {
                if let Statement::Let {
                    syntax: LetSyntax::Authored,
                    mutable: false,
                    declared: None,
                    name,
                    value:
                        Expr {
                            kind: ExprKind::Var(target),
                            ..
                        },
                    span,
                    ..
                } = s
                {
                    locals
                        .aliases
                        .insert(name.clone(), (target.clone(), span.end));
                }
            }
        }
        Ok(locals)
    }

    fn select<'a>(
        &'a mut self,
        name: &'a str,
        span: Span,
        functions: &BTreeMap<&str, &Function>,
    ) -> Option<&'a str> {
        if !self.names.contains_key(name) {
            return Some(name);
        }
        let (target, end) = self.aliases.get(name)?;
        if *end > span.start
            || self.names[name] != 1
            || self.names.contains_key(target)
            || functions.contains_key(name)
            || !crate::source_verify::valid_local_name(name)
        {
            return None;
        }
        self.erased.insert(name.to_owned());
        Some(target)
    }

    fn finish(self, program: &Program, f: &mut Function) -> Result<(), Diagnostic> {
        if self.erased.is_empty() {
            return Ok(());
        }
        if let ExprKind::Block { statements, .. } = &mut f.body.kind {
            statements
                .retain(|s| !matches!(s,Statement::Let{name,..} if self.erased.contains(name)));
        }
        walk_function(f, &mut |e| {
            let bad = match &e.kind {
                ExprKind::Var(v) | ExprKind::Call { name: v, .. } => self.erased.contains(v),
                ExprKind::Block { statements, .. } => statements
                    .iter()
                    .any(|s| matches!(s,Statement::Assign{name,..} if self.erased.contains(name))),
                _ => false,
            };
            if bad {
                return Err(error(
                    program,
                    e.span,
                    "a static callback alias cannot escape, be assigned or be invoked indirectly",
                ));
            }
            Ok(())
        })
    }
}

pub(super) fn lower(
    program: &Program,
    rows: &mut Vec<serde_json::Value>,
) -> Result<Option<Program>, Diagnostic> {
    lower_with_calls(program, rows, |_, _| {})
}

// Infer only from a complete, validated expansion. In particular a malformed
// alias or shadowed target cannot seed a partial set of permissions.
pub(in crate::parser) fn inferred_calls(
    program: &Program,
    index: &BTreeMap<&str, usize>,
) -> BTreeSet<(usize, usize)> {
    let mut calls = BTreeSet::new();
    if present(program)
        && program.functions.iter().any(|f| f.effects.is_empty())
        && lower_with_calls(program, &mut Vec::new(), |caller, callee| {
            if let (Some(&from), Some(&to)) = (index.get(caller), index.get(callee)) {
                if program.functions[from].effects.is_empty() {
                    calls.insert((from, to));
                }
            }
        })
        .is_err()
    {
        calls.clear();
    }
    calls
}

fn lower_with_calls(
    program: &Program,
    rows: &mut Vec<serde_json::Value>,
    mut notify: impl FnMut(&str, &str),
) -> Result<Option<Program>, Diagnostic> {
    if !present(program) {
        return Ok(None);
    }
    if program.permits.iter().any(|effect| {
        effect.strip_prefix("callback.").is_some_and(|name| {
            !native_callback_effect(program, effect)
                || program
                    .functions
                    .iter()
                    .any(|f| marker(program, f) == Some(name))
        })
    }) {
        return Err(error(
            program,
            program.functions[0].name_span,
            "callback rows cannot be granted by a module permit",
        ));
    }
    let mut templates = BTreeMap::new();
    let mut functions = BTreeMap::new();
    for f in &program.functions {
        if functions.insert(f.name.as_str(), f).is_some() {
            return Err(error(
                program,
                f.name_span,
                "ambiguous function name in callback program",
            ));
        }
        if let Some(name) = marker(program, f) {
            templates.insert(f.name.as_str(), (f, template_slot(program, f, name)?));
        }
    }
    let mut private = fresh_names(program);
    let mut lowered = program.clone();
    let mut instances = BTreeMap::<(&str, &str), Function>::new();
    let mut bytes = 0usize;
    let mut choices = choices::Choices::default();
    for f in &mut lowered.functions {
        if let Some((_, slot)) = templates.get(f.name.as_str()) {
            validate_body(program, f, *slot)?;
            // This witness must type-check even if the helper is never called.
            f.effects.clear();
        }
        for contract in f.requires.iter_mut().chain(&mut f.ensures) {
            walk(contract, &mut |e| {
                if matches!(&e.kind, ExprKind::Call { name, .. } if templates.contains_key(name.as_str()))
                {
                    return Err(error(
                        program,
                        e.span,
                        "a contract cannot instantiate a callback effect",
                    ));
                }
                Ok(())
            })?;
        }
        let mut locals = Locals::collect(f)?;
        let caller_is_template = templates.contains_key(f.name.as_str());
        if !caller_is_template && f.explicit_id && f.type_parameters.is_empty() {
            choices.expand(
                program,
                f,
                &mut locals,
                &functions,
                &templates,
                &mut private,
            )?;
        }
        walk(&mut f.body, &mut |e| {
            let ExprKind::Call {
                name,
                type_arguments,
                args,
            } = &mut e.kind
            else {
                return Ok(());
            };
            let Some(&(template, slot)) = templates.get(name.as_str()) else {
                return Ok(());
            };
            let reject = || {
                error(
                    program,
                    e.span,
                    format!(
                    "{} requires a statically named @id callback with the exact signature of `{}`",
                    template.name, template.params[slot].name
                ),
                )
            };
            if caller_is_template
                || locals.names.contains_key(name)
                || !type_arguments.is_empty()
                || args.len() != template.params.len()
            {
                return Err(reject());
            }
            let arg = &args[slot];
            let ExprKind::Var(v) = &arg.kind else {
                return Err(reject());
            };
            let selected = locals.select(v, arg.span, &functions).ok_or_else(reject)?;
            let target = *functions.get(selected).ok_or_else(reject)?;
            if !ordinary(target)
                || target.params.iter().any(|p| p.mode != ParamMode::Value)
                || marker(program, target).is_some()
                || !matches!(&template.params[slot].ty, Type::Function{parameters,result} if **result==target.return_type && target.params.iter().map(|p|&p.ty).eq(parameters))
            {
                return Err(reject());
            }
            notify(&f.name, &target.name);
            let key = (template.name.as_str(), target.name.as_str());
            if !instances.contains_key(&key) {
                bytes = bytes
                    .saturating_add(template.span.end.saturating_sub(template.span.start).max(1));
                if instances.len() >= 64 || bytes > 1024 * 1024 {
                    return Err(error(
                        program,
                        e.span,
                        "callback specializations exceed 64 functions or 1 MiB of function source",
                    ));
                }
                let instance = specialize(
                    program,
                    template,
                    slot,
                    target,
                    private.next().expect("bounded callback instances"),
                )?;
                rows.push(serde_json::json!({
                    "template_id": template.stable_id, "callback_id": target.stable_id,
                    "instance_id": instance.stable_id, "effects": instance.effects,
                }));
                instances.insert(key, instance);
            }
            name.clone_from(&instances[&key].name);
            args.remove(slot);
            Ok(())
        })?;
        locals.finish(program, f)?;
    }
    choices.annotate(rows);
    let prints = instances.values().any(|f| {
        f.effects
            .iter()
            .any(|e| matches!(e.as_str(), "process.stdout.write" | "process.stderr.write"))
    });
    lowered.functions.extend(instances.into_values());
    // The parser's ordinary census cannot see edges through the parameter.
    // Once those edges are direct, count paths again before verification.
    // A runtime-bounded append retains its checked failure and output budget.
    if prints
        && lowered.permits.iter().all(|effect| {
            crate::source_command::admits_single_file(effect)
                || crate::source_grants::needs_flag(effect)
        })
        && super::super::repeated_writes::repeats(&lowered, false, true)
    {
        for f in &mut lowered.functions {
            walk(&mut f.body, &mut |e| {
                if let ExprKind::Call { name, .. } = &mut e.kind {
                    match name.as_str() {
                        crate::host_io_ops::STDOUT_WRITE_NAME => {
                            crate::command_io_ops::STDOUT_APPEND_NAME.clone_into(name)
                        }
                        crate::command_io_ops::STDERR_WRITE_NAME => {
                            crate::command_io_ops::STDERR_APPEND_NAME.clone_into(name)
                        }
                        _ => {}
                    }
                }
                Ok(())
            })?;
        }
    }
    Ok(Some(lowered))
}
