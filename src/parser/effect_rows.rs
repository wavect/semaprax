//! Static callback effects. No effectful function pointer enters the IR.
//! The ordinary verifier checks a pure witness and each direct call instance.
//! A helper may forward its callback to another helper. Each link of such a
//! chain gets its own instance, so the chain also ends in direct calls.
use super::{fresh_names, shadows, walk, walk_function};
use crate::ast::{Expr, ExprKind, Function, LetSyntax, ParamMode, Program, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::source_verify::is_scalar_source_type as scalar;
use std::collections::{BTreeMap, BTreeSet};

#[path = "effect_choices.rs"]
mod choices;

/// The most helpers that one callback passes through, with the one that calls it.
const MAX_CHAIN: usize = 16;

/// Each helper with a symbolic effect, by name, with its callback slot.
type Templates<'p> = BTreeMap<&'p str, (&'p Function, usize)>;
/// The helpers to which each helper forwards its callback.
type Forwards<'p> = BTreeMap<&'p str, BTreeSet<&'p str>>;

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

fn symbolic<'a>(program: &Program, f: &Function, effect: &'a str) -> Option<&'a str> {
    let name = effect.strip_prefix("callback.")?;
    (f.params
        .iter()
        .any(|param| param.name == name && matches!(param.ty, Type::Function { .. }))
        || !native_callback_effect(program, effect))
    .then_some(name)
}

fn marker<'a>(program: &Program, f: &'a Function) -> Option<&'a str> {
    f.effects
        .iter()
        .find_map(|effect| symbolic(program, f, effect))
}

/// The effects that a helper has whatever its callback does, including
/// native callback imports authorized independently of the symbolic slot.
fn own_effects<'a>(program: &'a Program, f: &'a Function) -> impl Iterator<Item = &'a String> {
    f.effects
        .iter()
        .filter(move |effect| symbolic(program, f, effect).is_none())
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
        "uses {{ callback.{name} }} requires one named scalar function parameter on an ordinary @id helper and no second callback effect"))
    };
    let slot = f
        .params
        .iter()
        .position(|p| p.name == name)
        .ok_or_else(bad)?;
    if !ordinary(f)
        || own_effects(program, f).count() + 1 != f.effects.len()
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

/// Check every use of the callback, and give the helpers that receive it.
fn validate_body<'p>(
    program: &Program,
    f: &mut Function,
    slot: usize,
    templates: &Templates<'p>,
) -> Result<BTreeSet<&'p str>, Diagnostic> {
    let name = f.params[slot].name.clone();
    let signature = f.params[slot].ty.clone();
    let helper = f.name.clone();
    let locals = Locals::collect(f)?;
    let mut invoked = false;
    let mut forwards = BTreeSet::new();
    // The walk reaches an argument before its call. What no call claims escapes.
    let mut escapes = Vec::<Span>::new();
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
        if shadows(e, &mut |v| v == name) {
            return Err(error(
                program,
                e.span,
                format!("a binding hides the callback effect parameter `{name}`"),
            ));
        }
        match &e.kind {
            ExprKind::Var(v) if *v == name => escapes.push(e.span),
            // The parameter hides a function of the file with its name.
            ExprKind::Call { name: v, .. } if *v == name => invoked = true,
            ExprKind::Call {
                name: v,
                type_arguments,
                args,
            } => {
                let Some(&(callee, at)) = templates.get(v.as_str()) else {
                    return Ok(());
                };
                let forwarded = args.get(at).filter(|arg| {
                    matches!(&arg.kind, ExprKind::Var(a) if *a == name)
                        && type_arguments.is_empty()
                        && args.len() == callee.params.len()
                        && callee.params[at].ty == signature
                        && !locals.names.contains_key(v)
                });
                let Some(arg) = forwarded else {
                    return Err(error(
                        program,
                        e.span,
                        format!(
                            "`{helper}` may call `{v}` only with its own callback `{name}` and the exact signature of `{}`",
                            callee.params[at].name
                        ),
                    ));
                };
                if let Some(place) = escapes.iter().rposition(|span| *span == arg.span) {
                    escapes.remove(place);
                }
                forwards.insert(callee.name.as_str());
            }
            _ => {}
        }
        Ok(())
    })?;
    if let Some(span) = escapes.first() {
        return Err(error(
            program,
            *span,
            "a callback effect parameter may only be invoked directly or forwarded to a helper that declares its callback effect",
        ));
    }
    if !invoked && forwards.is_empty() {
        return Err(error(
            program,
            f.name_span,
            "the declared callback effect must be invoked or forwarded",
        ));
    }
    Ok(forwards)
}

/// Refuse a chain that returns to one of its helpers or is too long. Returns
/// the number of helpers from `name` to the last one.
fn chain<'p>(
    program: &Program,
    templates: &Templates<'p>,
    forwards: &Forwards<'p>,
    name: &'p str,
    path: &mut Vec<&'p str>,
    known: &mut BTreeMap<&'p str, usize>,
) -> Result<usize, Diagnostic> {
    if let Some(length) = known.get(name) {
        return Ok(*length);
    }
    let span = templates[name].0.name_span;
    let long = || {
        let reason = format!("a callback may pass through at most {MAX_CHAIN} helpers");
        error(program, span, reason)
    };
    if let Some(start) = path.iter().position(|seen| *seen == name) {
        let cycle = path[start..].join("` -> `");
        return Err(error(
            program,
            span,
            format!("callback forwarding cannot be recursive: `{cycle}` -> `{name}`"),
        ));
    }
    if path.len() >= MAX_CHAIN {
        return Err(long());
    }
    path.push(name);
    let mut length = 1;
    for next in &forwards[name] {
        length = length.max(1 + chain(program, templates, forwards, *next, path, known)?);
    }
    path.pop();
    if length > MAX_CHAIN {
        return Err(long());
    }
    known.insert(name, length);
    Ok(length)
}

/// The concrete helpers, each made once for one callback.
struct Instances<'p, 'r> {
    program: &'p Program,
    templates: &'r Templates<'p>,
    forwards: &'r Forwards<'p>,
    made: BTreeMap<(&'p str, &'p str), Function>,
    bytes: usize,
}

impl<'p> Instances<'p, '_> {
    /// Make the instance of `name` for `target`, after those it forwards to.
    fn require(
        &mut self,
        name: &'p str,
        target: &'p Function,
        span: Span,
        private: &mut dyn Iterator<Item = String>,
        rows: &mut Vec<serde_json::Value>,
    ) -> Result<(), Diagnostic> {
        let callback = target.name.as_str();
        if self.made.contains_key(&(name, callback)) {
            return Ok(());
        }
        let (templates, forwards) = (self.templates, self.forwards);
        for next in &forwards[name] {
            self.require(*next, target, span, private, rows)?;
        }
        let (template, slot) = templates[name];
        self.bytes = self
            .bytes
            .saturating_add(template.span.end.saturating_sub(template.span.start).max(1));
        if self.made.len() >= 64 || self.bytes > 1024 * 1024 {
            return Err(error(
                self.program,
                span,
                "callback specializations exceed 64 functions or 1 MiB of function source",
            ));
        }
        let mut effects: BTreeSet<String> = own_effects(self.program, template)
            .chain(&target.effects)
            .cloned()
            .collect();
        let mut callees = BTreeMap::new();
        let mut links = Vec::new();
        for next in &forwards[name] {
            let instance = &self.made[&(*next, callback)];
            effects.extend(instance.effects.iter().cloned());
            callees.insert(*next, (instance.name.as_str(), templates[*next].1));
            links.push(serde_json::json!({
                "template_id": templates[*next].0.stable_id, "instance_id": instance.stable_id,
            }));
        }
        let mut instance = specialize(
            self.program,
            template,
            slot,
            target,
            &callees,
            private.next().expect("bounded callback instances"),
        )?;
        instance.effects = effects.into_iter().collect();
        let mut row = serde_json::json!({
            "template_id": template.stable_id, "callback_id": target.stable_id,
            "instance_id": instance.stable_id, "effects": instance.effects,
            "helper_effects": own_effects(self.program, template).collect::<BTreeSet<_>>(),
            "callback_effects": target.effects.iter().collect::<BTreeSet<_>>(),
        });
        if !links.is_empty() {
            row["forwards"] = links.into();
        }
        rows.push(row);
        self.made.insert((name, callback), instance);
        Ok(())
    }
}

fn specialize(
    program: &Program,
    template: &Function,
    slot: usize,
    target: &Function,
    // Helper name -> its instance for the same target, and its callback slot.
    callees: &BTreeMap<&str, (&str, usize)>,
    name: String,
) -> Result<Function, Diagnostic> {
    let mut instance = template.clone();
    let parameter = instance.params.remove(slot);
    instance.name = name;
    instance.stable_id = format!("{}#callback[{}]", template.stable_id, target.stable_id);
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
        if let ExprKind::Call { name, args, .. } = &mut e.kind {
            if *name == parameter.name {
                name.clone_from(&target.name);
            } else if let Some(&(callee, at)) = callees.get(name.as_str()) {
                args.remove(at);
                callee.clone_into(name);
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
    let mut forwards = Forwards::new();
    for f in &mut lowered.functions {
        if let Some(&(template, slot)) = templates.get(f.name.as_str()) {
            let callees = validate_body(program, f, slot, &templates)?;
            forwards.insert(template.name.as_str(), callees);
            // This witness must type-check even if the helper is never called.
            // It keeps its own effects, so a call of the next helper in a
            // chain is checked against the authored `uses`.
            f.effects = own_effects(program, template).cloned().collect();
        }
    }
    let mut known = BTreeMap::new();
    for name in templates.keys() {
        chain(
            program,
            &templates,
            &forwards,
            *name,
            &mut Vec::new(),
            &mut known,
        )?;
    }
    let mut instances = Instances {
        program,
        templates: &templates,
        forwards: &forwards,
        made: BTreeMap::new(),
        bytes: 0,
    };
    let mut choices = choices::Choices::default();
    for f in &mut lowered.functions {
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
        // `validate_body` has checked each call that a witness forwards.
        if templates.contains_key(f.name.as_str()) {
            continue;
        }
        let mut locals = Locals::collect(f)?;
        if f.explicit_id && f.type_parameters.is_empty() {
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
            if locals.names.contains_key(name)
                || !type_arguments.is_empty()
                || args.len() != template.params.len()
            {
                return Err(reject());
            }
            let arg = &args[slot];
            let ExprKind::Var(v) = &arg.kind else {
                return Err(reject());
            };
            let parameter = f.params.iter().find(|p| p.name == *v);
            if parameter.is_some_and(|p| matches!(p.ty, Type::Function { .. })) {
                return Err(error(
                    program,
                    arg.span,
                    format!(
                        "`{}` must declare `callback.{v}` in its `uses` to forward `{v}` to `{}`",
                        f.name, template.name
                    ),
                ));
            }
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
            instances.require(key.0, target, e.span, &mut private, rows)?;
            name.clone_from(&instances.made[&key].name);
            args.remove(slot);
            Ok(())
        })?;
        locals.finish(program, f)?;
    }
    choices.annotate(rows);
    let prints = instances.made.values().any(|f| {
        f.effects
            .iter()
            .any(|e| matches!(e.as_str(), "process.stdout.write" | "process.stderr.write"))
    });
    lowered.functions.extend(instances.made.into_values());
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
