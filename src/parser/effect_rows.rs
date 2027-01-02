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

/// The most callbacks that one helper takes.
const MAX_SLOTS: usize = 2;

/// Each helper with a symbolic effect, by name, with the parameter positions
/// of its callbacks in ascending order.
type Templates<'p> = BTreeMap<&'p str, (&'p Function, Vec<usize>)>;
/// A helper that receives callbacks. For each of its slots, in order, the
/// index of the callback among those of the helper that forwards it.
type Forward<'p> = (&'p str, Vec<usize>);
/// The helpers to which each helper forwards its callbacks.
type Forwards<'p> = BTreeMap<&'p str, BTreeSet<Forward<'p>>>;
/// A helper and the name of the target in each of its slots.
type Key<'p> = (&'p str, Vec<&'p str>);

fn key<'p>(name: &'p str, targets: &[&'p Function]) -> Key<'p> {
    (name, targets.iter().map(|f| f.name.as_str()).collect())
}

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
}

fn template_slots(program: &Program, f: &Function) -> Result<Vec<usize>, Diagnostic> {
    let names: Vec<&str> = f
        .effects
        .iter()
        .filter_map(|effect| symbolic(program, f, effect))
        .collect();
    let bad = |name: &str| {
        error(program, f.name_span, format!(
        "uses {{ callback.{name} }} requires a named scalar function parameter on an ordinary @id helper with at most {MAX_SLOTS} callback effects, each for its own parameter"))
    };
    let mut slots = Vec::with_capacity(names.len());
    for name in &names {
        let slot = f
            .params
            .iter()
            .position(|p| p.name == *name)
            .filter(|slot| !slots.contains(slot))
            .ok_or_else(|| bad(name))?;
        if slots.len() == MAX_SLOTS
            || f.params[slot].mode != ParamMode::Value
            || !matches!(&f.params[slot].ty, Type::Function { parameters, result } if parameters.len() <= 8 && parameters.iter().all(scalar) && scalar(result))
        {
            return Err(bad(name));
        }
        slots.push(slot);
    }
    // A helper can build a private vector and return it through the ordinary
    // owned-result path. Never admit an owned callback result on that basis.
    let vector = matches!(&f.return_type, Type::Named { name, arguments }
        if name == "Vec" && matches!(arguments.as_slice(), [Type::I64]));
    if !ordinary(f) || f.params.len() > 8 || !(scalar(&f.return_type) || vector) {
        return Err(bad(names[0]));
    }
    for (i, p) in f.params.iter().enumerate() {
        if slots.contains(&i) {
            continue;
        }
        if matches!(p.ty, Type::Function { .. }) {
            return Err(error(
                program,
                f.name_span,
                format!(
                    "`{}` must declare `callback.{1}` in its `uses` for its function parameter `{1}`",
                    f.name, p.name
                ),
            ));
        }
        let admitted = match p.mode {
            ParamMode::Value => scalar(&p.ty),
            ParamMode::Borrow => matches!(&p.ty, Type::Named { name, arguments }
                if name == "Vec" && matches!(arguments.as_slice(), [item] if scalar(item))),
            _ => false,
        };
        if !admitted {
            return Err(bad(names[0]));
        }
    }
    slots.sort_unstable();
    Ok(slots)
}

/// Check every use of the callbacks, and give the helpers that receive them.
fn validate_body<'p>(
    program: &Program,
    f: &mut Function,
    slots: &[usize],
    templates: &Templates<'p>,
) -> Result<BTreeSet<Forward<'p>>, Diagnostic> {
    let callbacks: Vec<(String, Type)> = slots
        .iter()
        .map(|&slot| (f.params[slot].name.clone(), f.params[slot].ty.clone()))
        .collect();
    let own = |v: &str| callbacks.iter().position(|(name, _)| name == v);
    let helper = f.name.clone();
    let locals = Locals::collect(f)?;
    let mut used = vec![false; callbacks.len()];
    let mut forwards = BTreeSet::new();
    // The walk reaches an argument before its call. What no call claims escapes.
    let mut escapes = Vec::<Span>::new();
    for contract in f.requires.iter_mut().chain(&mut f.ensures) {
        walk(contract, &mut |e| {
            if matches!(&e.kind,ExprKind::Var(v)|ExprKind::Call{name:v,..} if own(v).is_some()) {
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
        let mut hidden = None;
        shadows(e, &mut |v| {
            hidden = own(v);
            hidden.is_some()
        });
        if let Some(at) = hidden {
            return Err(error(
                program,
                e.span,
                format!(
                    "a binding hides the callback effect parameter `{}`",
                    callbacks[at].0
                ),
            ));
        }
        match &e.kind {
            ExprKind::Var(v) if own(v).is_some() => escapes.push(e.span),
            ExprKind::Call {
                name: v,
                type_arguments,
                args,
            } => {
                // The parameter hides a function of the file with its name.
                if let Some(at) = own(v) {
                    used[at] = true;
                    return Ok(());
                }
                let Some(&(callee, ref slots)) = templates.get(v.as_str()) else {
                    return Ok(());
                };
                let callable = type_arguments.is_empty()
                    && args.len() == callee.params.len()
                    && !locals.names.contains_key(v);
                let mut binding = Vec::with_capacity(slots.len());
                for &at in slots {
                    let forwarded = args.get(at).filter(|_| callable).and_then(|arg| {
                        let ExprKind::Var(a) = &arg.kind else {
                            return None;
                        };
                        let from = own(a)?;
                        (callee.params[at].ty == callbacks[from].1).then_some((arg, from))
                    });
                    let Some((arg, from)) = forwarded else {
                        let names: Vec<&str> =
                            callbacks.iter().map(|(name, _)| name.as_str()).collect();
                        return Err(error(
                            program,
                            e.span,
                            format!(
                                "`{helper}` may call `{v}` only with its own callback `{}` and the exact signature of `{}`",
                                names.join("` or `"),
                                callee.params[at].name
                            ),
                        ));
                    };
                    if let Some(place) = escapes.iter().rposition(|span| *span == arg.span) {
                        escapes.remove(place);
                    }
                    used[from] = true;
                    binding.push(from);
                }
                forwards.insert((callee.name.as_str(), binding));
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
    if let Some(at) = used.iter().position(|used| !used) {
        return Err(error(
            program,
            f.name_span,
            format!(
                "the declared callback effect must be invoked or forwarded: `callback.{}` in `{helper}`",
                callbacks[at].0
            ),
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
    for (next, _) in &forwards[name] {
        length = length.max(1 + chain(program, templates, forwards, *next, path, known)?);
    }
    path.pop();
    if length > MAX_CHAIN {
        return Err(long());
    }
    known.insert(name, length);
    Ok(length)
}

/// The concrete helpers, each made once for one ordered list of callbacks.
struct Instances<'p, 'r> {
    program: &'p Program,
    templates: &'r Templates<'p>,
    forwards: &'r Forwards<'p>,
    made: BTreeMap<Key<'p>, Function>,
    bytes: usize,
}

/// A helper that an instance forwards to: its callback slots and, for each
/// binding of them, the private name of the instance to call.
type Links<'a> = BTreeMap<&'a str, (&'a [usize], Vec<(&'a [usize], &'a str)>)>;

impl<'p> Instances<'p, '_> {
    /// Make the instance of `name` for `targets`, after those it forwards to.
    fn require(
        &mut self,
        name: &'p str,
        targets: &[&'p Function],
        span: Span,
        private: &mut dyn Iterator<Item = String>,
        rows: &mut Vec<serde_json::Value>,
    ) -> Result<(), Diagnostic> {
        if self.made.contains_key(&key(name, targets)) {
            return Ok(());
        }
        let (templates, forwards) = (self.templates, self.forwards);
        let passed = |binding: &[usize]| -> Vec<&'p Function> {
            binding.iter().map(|&from| targets[from]).collect()
        };
        for (next, binding) in &forwards[name] {
            self.require(*next, &passed(binding), span, private, rows)?;
        }
        let &(template, ref slots) = &templates[name];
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
            .chain(targets.iter().flat_map(|target| target.effects.iter()))
            .cloned()
            .collect();
        let mut callees = Links::new();
        let mut links = Vec::new();
        for (next, binding) in &forwards[name] {
            let instance = &self.made[&key(*next, &passed(binding))];
            let (callee, at) = &templates[*next];
            effects.extend(instance.effects.iter().cloned());
            callees
                .entry(*next)
                .or_insert_with(|| (at.as_slice(), Vec::new()))
                .1
                .push((binding.as_slice(), instance.name.as_str()));
            let link = serde_json::json!({
                "template_id": callee.stable_id, "instance_id": instance.stable_id,
            });
            // Two bindings of one helper agree when their targets do.
            if !links.contains(&link) {
                links.push(link);
            }
        }
        let mut instance = specialize(
            self.program,
            template,
            slots,
            targets,
            &callees,
            private.next().expect("bounded callback instances"),
        )?;
        instance.effects = effects.into_iter().collect();
        let helper_effects = own_effects(self.program, template).collect::<BTreeSet<_>>();
        let mut row = if let [target] = targets {
            serde_json::json!({
                "template_id": template.stable_id, "callback_id": target.stable_id,
                "instance_id": instance.stable_id, "effects": instance.effects,
                "helper_effects": helper_effects,
                "callback_effects": target.effects.iter().collect::<BTreeSet<_>>(),
            })
        } else {
            let callbacks = slots
                .iter()
                .zip(targets)
                .map(|(&slot, target)| {
                    serde_json::json!({
                        "parameter": template.params[slot].name, "callback_id": target.stable_id,
                        "effects": target.effects.iter().collect::<BTreeSet<_>>(),
                    })
                })
                .collect::<Vec<_>>();
            serde_json::json!({
                "template_id": template.stable_id, "callbacks": callbacks,
                "instance_id": instance.stable_id, "effects": instance.effects,
                "helper_effects": helper_effects,
            })
        };
        if !links.is_empty() {
            row["forwards"] = links.into();
        }
        rows.push(row);
        self.made.insert(key(name, targets), instance);
        Ok(())
    }
}

fn specialize(
    program: &Program,
    template: &Function,
    slots: &[usize],
    targets: &[&Function],
    callees: &Links<'_>,
    name: String,
) -> Result<Function, Diagnostic> {
    let mut instance = template.clone();
    for &slot in slots.iter().rev() {
        instance.params.remove(slot);
    }
    instance.name = name;
    // A binding identity has no bracket, so the list has one reading.
    let identities: Vec<&str> = targets.iter().map(|f| f.stable_id.as_str()).collect();
    instance.stable_id = format!("{}#callback[{}]", template.stable_id, identities.join("]["));
    let parameter = |v: &str| {
        slots
            .iter()
            .position(|&slot| template.params[slot].name == v)
    };
    let target = |v: &str| targets.iter().position(|f| f.name == v);
    let collision = |span, at: usize| {
        let name = &targets[at].name;
        let reason = format!("a helper binding hides callback target `{name}`");
        error(program, span, reason)
    };
    if let Some(at) = instance.params.iter().find_map(|p| target(&p.name)) {
        return Err(collision(template.name_span, at));
    }
    // Each call is rewritten once. A target that has the name of the other
    // parameter therefore stays the target.
    walk(&mut instance.body, &mut |e| {
        let mut hidden = None;
        shadows(e, &mut |v| {
            hidden = target(v);
            hidden.is_some()
        });
        if let Some(at) = hidden {
            return Err(collision(e.span, at));
        }
        if let ExprKind::Call { name, args, .. } = &mut e.kind {
            if let Some(at) = parameter(name) {
                name.clone_from(&targets[at].name);
            } else if let Some((at, links)) = callees.get(name.as_str()) {
                let binding: Vec<usize> = at
                    .iter()
                    .filter_map(|&at| match &args[at].kind {
                        ExprKind::Var(v) => parameter(v),
                        _ => None,
                    })
                    .collect();
                let &(_, callee) = links
                    .iter()
                    .find(|(known, _)| *known == binding.as_slice())
                    .expect("validated callback forwarding");
                for &at in at.iter().rev() {
                    args.remove(at);
                }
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
                || program.functions.iter().any(|f| {
                    f.effects
                        .iter()
                        .any(|effect| symbolic(program, f, effect) == Some(name))
                })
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
        if marker(program, f).is_some() {
            templates.insert(f.name.as_str(), (f, template_slots(program, f)?));
        }
    }
    let mut private = fresh_names(program);
    let mut lowered = program.clone();
    let mut forwards = Forwards::new();
    for f in &mut lowered.functions {
        if let Some(&(template, ref slots)) = templates.get(f.name.as_str()) {
            let callees = validate_body(program, f, slots, &templates)?;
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
            let span = e.span;
            let ExprKind::Call {
                name,
                type_arguments,
                args,
            } = &mut e.kind
            else {
                return Ok(());
            };
            let Some(&(template, ref slots)) = templates.get(name.as_str()) else {
                return Ok(());
            };
            let reject = |slot: usize| {
                error(
                    program,
                    span,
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
                return Err(reject(slots[0]));
            }
            let mut targets = Vec::with_capacity(slots.len());
            for &slot in slots {
                let arg = &args[slot];
                let ExprKind::Var(v) = &arg.kind else {
                    return Err(reject(slot));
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
                let selected = locals
                    .select(v, arg.span, &functions)
                    .ok_or_else(|| reject(slot))?;
                let target = *functions.get(selected).ok_or_else(|| reject(slot))?;
                if !ordinary(target)
                    || !scalar(&target.return_type)
                    || target.params.iter().any(|p| p.mode != ParamMode::Value)
                    || marker(program, target).is_some()
                    || !matches!(&template.params[slot].ty, Type::Function{parameters,result} if **result==target.return_type && target.params.iter().map(|p|&p.ty).eq(parameters))
                {
                    return Err(reject(slot));
                }
                targets.push(target);
            }
            for target in &targets {
                notify(&f.name, &target.name);
            }
            let helper = template.name.as_str();
            instances.require(helper, &targets, span, &mut private, rows)?;
            name.clone_from(&instances.made[&key(helper, &targets)].name);
            for &slot in slots.iter().rev() {
                args.remove(slot);
            }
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
                || crate::source_verify::provider_mode::restricted(effect).is_some()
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
