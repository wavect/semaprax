//! Resolve immutable local aliases at closure creation. Keep the original
//! binding in the checked program so normal verification still checks its
//! type, purity, identity and any other uses. A selected call uses the
//! ordinary direct-call graph edge and consumes no environment slot.
use super::{shadows, walk};
use crate::ast::{Expr, ExprKind, Function, LetSyntax, ParamMode, Program, Statement};
use crate::diagnostic::Diagnostic;
use crate::source_verify::is_scalar_source_type as scalar;
use std::collections::{BTreeMap, BTreeSet};

fn alias(statement: &Statement) -> Option<(&str, &str)> {
    if let Statement::Let {
        syntax: LetSyntax::Authored,
        name,
        mutable: false,
        declared: None,
        value: Expr {
            kind: ExprKind::Var(target),
            ..
        },
        ..
    } = statement
    {
        return Some((name, target));
    }
    None
}

fn candidate(f: &Function) -> bool {
    let ExprKind::Block { statements, tail } = &f.body.kind else {
        return false;
    };
    f.type_parameters.is_empty() && f.yields.is_none() && f.follows.is_none()
        && statements.iter().any(|s| alias(s).is_some())
        && (matches!(tail.kind, ExprKind::Closure { .. }) || statements.iter().any(|s|
            matches!(s, Statement::Let { value, .. } if matches!(value.kind, ExprKind::Closure { .. }))))
}

fn ordinary(f: &Function) -> bool {
    f.explicit_id
        && f.name != "main"
        && crate::static_protocol::valid_binding_id(&f.stable_id)
        && f.type_parameters.is_empty()
        && f.effects.is_empty()
        && f.yields.is_none()
        && f.follows.is_none()
        && scalar(&f.return_type)
        && f.params.len() <= 8
        && f.params
            .iter()
            .all(|p| p.mode == ParamMode::Value && scalar(&p.ty))
}

pub(super) fn lower(program: &Program) -> Result<Option<Program>, Diagnostic> {
    if !program.functions.iter().any(candidate) {
        return Ok(None);
    }
    let mut names = BTreeSet::new();
    let mut targets = BTreeSet::new();
    for f in &program.functions {
        if names.insert(f.name.as_str()) && ordinary(f) {
            targets.insert(f.name.as_str());
        } else {
            targets.remove(f.name.as_str());
        }
    }
    let mut result = None;
    for (index, f) in program
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| candidate(f))
    {
        let mut body = f.body.clone();
        let mut binders = BTreeMap::<String, usize>::new();
        for p in &f.params {
            *binders.entry(p.name.clone()).or_default() += 1;
        }
        // A second binding anywhere is ambiguous for this static profile.
        walk(&mut body, &mut |e| {
            shadows(e, &mut |name| {
                *binders.entry(name.to_owned()).or_default() += 1;
                false
            });
            Ok(())
        })?;
        let ExprKind::Block { statements, tail } = &mut body.kind else {
            continue;
        };
        let mut aliases = BTreeMap::new();
        let mut changed = false;
        for statement in statements {
            if let Statement::Let { value, .. } = statement {
                changed |= resolve(value, &aliases)?;
            }
            // Only later statements can see this binding. Never use source
            // offsets as a substitute for lexical order in a transformed AST.
            if let Some((name, target)) = alias(statement) {
                if binders.get(name) == Some(&1)
                    && !binders.contains_key(target)
                    && !names.contains(name)
                    && targets.contains(target)
                    && target != f.name
                    && crate::source_verify::valid_local_name(name)
                {
                    aliases.insert(name.to_owned(), target.to_owned());
                }
            }
        }
        changed |= resolve(tail, &aliases)?;
        if changed {
            result.get_or_insert_with(|| program.clone()).functions[index].body = body;
        }
    }
    Ok(result)
}

fn resolve(value: &mut Expr, aliases: &BTreeMap<String, String>) -> Result<bool, Diagnostic> {
    let ExprKind::Closure {
        body,
        owning: false,
        retained: false,
        mutable: false,
        ..
    } = &mut value.kind
    else {
        return Ok(false);
    };
    if aliases.is_empty() {
        return Ok(false);
    }
    let mut changed = false;
    let mut nested = false;
    let mut candidate = body.clone();
    walk(&mut candidate, &mut |item| {
        match &mut item.kind {
            ExprKind::Closure { .. } => nested = true,
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if type_arguments.is_empty() => {
                if let Some(target) = aliases.get(name) {
                    name.clone_from(target);
                    changed = true;
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    if changed && !nested {
        *body = candidate;
        return Ok(true);
    }
    Ok(false)
}
