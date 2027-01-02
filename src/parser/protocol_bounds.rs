//! Single-file generic functions with one local static protocol bound (#3077).
//! Keep the authored AST for edits and formatting. Construct a private program
//! for the ordinary source verifier and HIR, with no new backend operation.

use super::inferred::{each_child, take};
use crate::ast::{
    Expr, ExprKind, Function, Program, ProtocolImplementation, Span, Statement, Type,
};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

/// A direct argument supplies evidence for an omitted type argument.
pub(super) fn receiver(function: &Function) -> Option<usize> {
    if function.protocol_bound().is_none() && function.field_bound().is_none() {
        return None;
    }
    let parameter = &function.type_parameters.first()?.name;
    function.params.iter().position(|p| names(&p.ty, parameter))
}

fn names(ty: &Type, parameter: &str) -> bool {
    matches!(ty, Type::Named { name, arguments } if arguments.is_empty() && name == parameter)
}

fn error(program: &Program, span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("SPX-Q107", message, span).at_path(&program.path)
}

struct Bound<'a> {
    protocol: &'a str,
    // Source record name -> fresh private callee name.
    instances: BTreeMap<&'a str, String>,
}

type Bounds<'a> = BTreeMap<&'a str, Bound<'a>>;

#[path = "composed_closures.rs"]
mod composed_closures;

#[path = "effect_rows.rs"]
mod effect_rows;
pub(super) use effect_rows::inferred_calls;

#[path = "field_bounds.rs"]
mod field_bounds;

#[path = "option_callbacks.rs"]
mod option_callbacks;
pub(super) use option_callbacks::Hints as OptionHints;

pub(crate) fn lower(program: &Program) -> Result<Option<Program>, Diagnostic> {
    lower_with_options(program, &mut Vec::new())
}

pub(crate) fn option_instances(program: &Program) -> Vec<serde_json::Value> {
    let mut rows = Vec::new();
    if option_callbacks::present(program) && lower_with_options(program, &mut rows).is_ok() {
        rows.sort_by(|a, b| a["instance_id"].as_str().cmp(&b["instance_id"].as_str()));
        return rows;
    }
    Vec::new()
}

fn lower_with_options(
    program: &Program,
    rows: &mut Vec<serde_json::Value>,
) -> Result<Option<Program>, Diagnostic> {
    let protocols = lower_bounds(program, &mut Vec::new())?;
    let effects = effect_rows::lower(protocols.as_ref().unwrap_or(program), &mut Vec::new())?;
    let composed =
        composed_closures::lower(effects.as_ref().or(protocols.as_ref()).unwrap_or(program))?;
    let prior = composed.or(effects).or(protocols);
    let options = option_callbacks::lower(prior.as_ref().unwrap_or(program), rows)?;
    Ok(options.or(prior))
}

pub(crate) fn effect_instances(program: &Program) -> Vec<serde_json::Value> {
    let mut rows = Vec::new();
    if effect_rows::present(program) {
        let Ok(protocols) = lower_bounds(program, &mut Vec::new()) else {
            return rows;
        };
        if effect_rows::lower(protocols.as_ref().unwrap_or(program), &mut rows).is_err() {
            return Vec::new();
        }
        rows.sort_by(|a, b| a["instance_id"].as_str().cmp(&b["instance_id"].as_str()));
    }
    rows
}

/// One row for each function with required fields, in source order.
pub(crate) fn field_instances(program: &Program) -> Vec<serde_json::Value> {
    let mut rows = Vec::new();
    if program.functions.iter().any(|f| f.field_bound().is_some())
        && lower_bounds(program, &mut rows).is_err()
    {
        rows.clear();
    }
    rows
}

/// Protocol bounds come first: their concrete bodies may read required fields.
fn lower_bounds(
    program: &Program,
    rows: &mut Vec<serde_json::Value>,
) -> Result<Option<Program>, Diagnostic> {
    let protocols = lower_protocols(program)?;
    let fields = field_bounds::lower(protocols.as_ref().unwrap_or(program), rows)?;
    Ok(fields.or(protocols))
}

fn lower_protocols(program: &Program) -> Result<Option<Program>, Diagnostic> {
    if !program
        .functions
        .iter()
        .any(|f| f.protocol_bound().is_some())
    {
        return Ok(None);
    }
    // Validate the authored IDs and complete impl tables before replacing
    // any declaration. The ordinary verifier validates the result again.
    crate::static_protocol::validate(program).map_err(|error| error.at_path(&program.path))?;
    let mut private = fresh_names(program);
    let mut names_in_use = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for function in &program.functions {
        if !names_in_use.insert(function.name.as_str()) {
            duplicates.insert(function.name.as_str());
        }
    }
    let mut bounds = Bounds::new();
    let mut instances = Vec::new();
    let mut bytes = 0usize;
    for function in &program.functions {
        let Some(name) = function.protocol_bound() else {
            continue;
        };
        crate::source_verify::check_bound_name(program, function)?;
        let refuse = |reason| error(program, function.name_span, reason);
        if function.type_parameters.len() != 1
            || receiver(function).is_none()
            || function.name == "main"
            || !function.effects.is_empty()
            || function.yields.is_some()
            || !crate::static_protocol::valid_binding_id(&function.stable_id)
            || function.stable_id.starts_with("semaprax.")
        {
            return Err(refuse(format!(
                "a function bounded by `{name}` needs one type parameter used directly by a parameter, a local identity and no effects"
            )));
        }
        if duplicates.contains(function.name.as_str()) {
            return Err(refuse(format!("duplicate function `{}`", function.name)));
        }
        let protocol = program
            .protocols
            .iter()
            .find(|p| p.name == name && p.explicit_id)
            .ok_or_else(|| {
                refuse(format!(
                    "unknown local protocol `{name}` with an explicit identity"
                ))
            })?;
        let mut bound = Bound {
            protocol: name,
            instances: BTreeMap::new(),
        };
        for implementation in program
            .implementations
            .iter()
            .filter(|i| i.protocol_id == protocol.stable_id)
        {
            // Bound the *expanded* source, including unused implementations.
            // Count a zero-width synthetic span as at least one byte.
            bytes =
                bytes.saturating_add(function.span.end.saturating_sub(function.span.start).max(1));
            if instances.len() >= 256 || bytes > 1024 * 1024 {
                return Err(Diagnostic::error(
                    "SPX-Q109",
                    "protocol specializations exceed 256 functions or 1 MiB of function source",
                    function.name_span,
                )
                .at_path(&program.path));
            }
            let record = program
                .types
                .iter()
                .find(|r| r.stable_id == implementation.receiver_id)
                .ok_or_else(|| refuse(format!("missing receiver for `{name}`")))?;
            let mut concrete = function.clone();
            let parameter = &function.type_parameters[0].name;
            concrete.type_parameters.clear();
            concrete.follows = None;
            // IDs depend on declaration identities, never on display names
            // or the order in which implementations are written.
            concrete.stable_id = instance_id(function, implementation);
            concrete.name = private.next().expect("bounded specialization inventory");
            bound
                .instances
                .insert(record.name.as_str(), concrete.name.clone());
            let mut receivers = BTreeSet::new();
            for param in &mut concrete.params {
                if names(&param.ty, parameter) {
                    param.ty = Type::Named {
                        name: record.name.clone(),
                        arguments: Vec::new(),
                    };
                    receivers.insert(param.name.clone());
                }
            }
            if names(&concrete.return_type, parameter) {
                concrete.return_type = Type::Named {
                    name: record.name.clone(),
                    arguments: Vec::new(),
                };
            }
            let targets = methods(program, protocol, implementation)?;
            let mut protected = |local: &str| {
                receivers.contains(local) || targets.values().any(|&target| target == local)
            };
            if concrete
                .params
                .iter()
                .any(|p| targets.values().any(|&target| target == p.name))
            {
                return Err(refuse(format!(
                    "a parameter shadows an implementation of `{name}`"
                )));
            }
            walk_function(&mut concrete, &mut |value| {
                if shadows(value, &mut protected) {
                    return Err(error(
                        program,
                        value.span,
                        format!("a local binding shadows a receiver or implementation of `{name}`"),
                    ));
                }
                let ExprKind::MethodCall {
                    receiver,
                    method,
                    type_arguments,
                    args,
                    ..
                } = &mut value.kind
                else {
                    return Ok(());
                };
                if !matches!(&receiver.kind, ExprKind::Var(v) if receivers.contains(v)) {
                    return Ok(());
                }
                let target = targets.get(method.as_str()).filter(|_| type_arguments.is_empty())
                    .ok_or_else(|| error(program, value.span, format!("protocol `{name}` has no such method `{method}` without type arguments")))?;
                let mut operands = Vec::with_capacity(args.len() + 1);
                operands.push(take(receiver));
                operands.append(args);
                value.kind = ExprKind::Call {
                    name: (*target).to_owned(),
                    type_arguments: Vec::new(),
                    args: operands,
                };
                Ok(())
            })?;
            instances.push(concrete);
        }
        bounds.insert(function.name.as_str(), bound);
    }

    let mut lowered = program.clone();
    lowered.functions.retain(|f| f.protocol_bound().is_none());
    lowered.functions.extend(instances);
    for function in &mut lowered.functions {
        walk_function(function, &mut |expr| bind_call(program, &bounds, expr))?;
    }
    // Even an unused template must have a body the ordinary verifier checks.
    for function in &program.functions {
        if let Some(bound) = bounds
            .get(function.name.as_str())
            .filter(|b| b.instances.is_empty())
        {
            return Err(error(
                program,
                function.name_span,
                format!(
                    "protocol `{}` has no local implementation for `{}`",
                    bound.protocol, function.name
                ),
            ));
        }
    }
    Ok(Some(lowered))
}

/// Choose identifiers disjoint from all written names, including unresolved
/// references. A call written by an author must never happen to find a helper.
fn fresh_names(program: &Program) -> impl Iterator<Item = String> {
    let source = crate::format::canonical(program);
    let taken: BTreeSet<String> = source
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| s.starts_with("_spx_bound_"))
        .map(str::to_owned)
        .collect();
    (0usize..)
        .map(|i| format!("_spx_bound_{i}"))
        .filter(move |s| !taken.contains(s))
}

pub(crate) fn instance_id(function: &Function, implementation: &ProtocolImplementation) -> String {
    format!("{}#bound[{}]", function.stable_id, implementation.stable_id)
}

fn methods<'a>(
    program: &'a Program,
    protocol: &'a crate::ast::ProtocolDeclaration,
    implementation: &ProtocolImplementation,
) -> Result<BTreeMap<&'a str, &'a str>, Diagnostic> {
    let mut targets = BTreeMap::new();
    for member in &implementation.members {
        let method = protocol
            .methods
            .iter()
            .find(|m| m.stable_id == member.method_id);
        let target = program
            .functions
            .iter()
            .find(|f| f.stable_id == member.function_id);
        let (Some(method), Some(target)) = (method, target) else {
            return Err(error(program, member.span, "unresolved protocol member"));
        };
        targets.insert(method.name.as_str(), target.name.as_str());
    }
    Ok(targets)
}

fn bind_call(program: &Program, bounds: &Bounds<'_>, value: &mut Expr) -> Result<(), Diagnostic> {
    let ExprKind::Call {
        name,
        type_arguments,
        ..
    } = &mut value.kind
    else {
        return Ok(());
    };
    let Some(bound) = bounds.get(name.as_str()) else {
        return Ok(());
    };
    let [argument] = type_arguments.as_slice() else {
        return Err(error(
            program,
            value.span,
            format!(
                "supply one record type for `{name}` implementing `{}`",
                bound.protocol
            ),
        ));
    };
    let target = match argument {
        Type::Named { name, arguments } if arguments.is_empty() => {
            bound.instances.get(name.as_str())
        }
        _ => None,
    };
    let Some(target) = target else {
        return Err(error(
            program,
            value.span,
            format!(
                "type `{argument}` has no implementation of protocol `{}` for `{name}`",
                bound.protocol
            ),
        ));
    };
    name.clone_from(target);
    type_arguments.clear();
    Ok(())
}

fn shadows(value: &Expr, protected: &mut dyn FnMut(&str) -> bool) -> bool {
    match &value.kind {
        ExprKind::Block { statements, .. } => statements.iter().any(|statement| match statement {
            Statement::Let { name, .. } => protected(name),
            Statement::For { item, .. } | Statement::ForOwn { item, .. } => protected(item),
            Statement::ForBorrow { item, index, .. } => {
                protected(item) || index.as_ref().is_some_and(|i| protected(&i.name))
            }
            _ => false,
        }),
        ExprKind::Closure { params, .. } => params.iter().any(|p| protected(&p.name)),
        ExprKind::Match { arms, .. } => arms.iter().any(|arm| {
            super::inferred::binders(&arm.pattern)
                .into_iter()
                .any(&mut *protected)
        }),
        _ => false,
    }
}

type Rewrite<'a> = dyn FnMut(&mut Expr) -> Result<(), Diagnostic> + 'a;

fn walk_function(function: &mut Function, rewrite: &mut Rewrite<'_>) -> Result<(), Diagnostic> {
    for root in function
        .requires
        .iter_mut()
        .chain(&mut function.ensures)
        .chain(std::iter::once(&mut function.body))
    {
        walk(root, rewrite)?;
    }
    Ok(())
}

fn walk(value: &mut Expr, rewrite: &mut Rewrite<'_>) -> Result<(), Diagnostic> {
    let mut result = Ok(());
    each_child(value, &mut |child| {
        if result.is_ok() {
            result = walk(child, rewrite);
        }
    });
    result?;
    rewrite(value)
}
