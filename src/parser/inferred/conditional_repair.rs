//! An immediate, covering repair after an optional field move (#4234).
//! Keep the continuation inside the selected edge, so neither the ownership
//! checker nor a backend ever needs to guess which bytes still exist.

use super::{is_scalar, take, Signature};
use crate::ast::{
    Expr, ExprKind, Function, LetSyntax, ParamMode, Program, Statement, Type, TypeDeclarationKind,
};
use std::collections::{BTreeMap, BTreeSet};

type Records<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;
type Functions = BTreeMap<String, Option<Signature>>;

pub(super) fn expand(program: &mut Program, functions: &Functions) {
    let mut records = Records::new();
    for ty in &program.types {
        let TypeDeclarationKind::Record { fields } = &ty.kind else {
            continue;
        };
        if ty.type_parameters.is_empty()
            && fields
                .iter()
                .all(|f| f.ty == Type::Bytes || is_scalar(&f.ty))
        {
            let bytes: BTreeSet<_> = fields
                .iter()
                .filter(|f| f.ty == Type::Bytes)
                .map(|f| f.name.as_str())
                .collect();
            if !bytes.is_empty() {
                records.insert(ty.name.as_str(), bytes);
            }
        }
    }
    if records.is_empty() {
        return;
    }
    for f in &mut program.functions {
        if let Some(index) = candidate(f, &records, functions) {
            distribute(&mut f.body, index);
        }
    }
}

fn binding(statement: &Statement) -> Option<(&str, &Expr)> {
    match statement {
        Statement::Let {
            syntax: LetSyntax::Authored,
            mutable: false,
            declared: None,
            name,
            value,
            ..
        } => Some((name, value)),
        _ => None,
    }
}

// One expansion per function, never recursively applied. Bound the copied
// tree before cloning, excluding scopes, exits, annotations and type trees.
fn small(expr: &Expr, remaining: &mut usize, depth: usize) -> bool {
    if depth > 16 || *remaining == 0 {
        return false;
    }
    *remaining -= 1;
    let mut child = |e: &Expr| small(e, remaining, depth + 1);
    match &expr.kind {
        ExprKind::Var(_)
        | ExprKind::Int(_)
        | ExprKind::Int32(_)
        | ExprKind::Uint32(_)
        | ExprKind::Uint8(_)
        | ExprKind::Usize(_)
        | ExprKind::Bool(_)
        | ExprKind::Float32(_)
        | ExprKind::Float64(_)
        | ExprKind::Char(_) => true,
        ExprKind::Unary { value, .. } => child(value),
        ExprKind::Binary { left, right, .. } => child(left) && child(right),
        ExprKind::Call {
            type_arguments,
            args,
            ..
        } => type_arguments.is_empty() && args.iter().all(child),
        ExprKind::UpdateRecord { base, fields } => {
            child(base) && fields.iter().all(|f| child(&f.value))
        }
        ExprKind::Project { base, .. } => child(base),
        _ => false,
    }
}

fn candidate(f: &Function, records: &Records<'_>, functions: &Functions) -> Option<usize> {
    if !f.type_parameters.is_empty()
        || !is_scalar(&f.return_type)
        || !f.effects.is_empty()
        || f.yields.is_some()
        || f.follows.is_some()
        || !f.ensures.is_empty()
        || !f.requires.is_empty()
    {
        return None;
    }
    let ExprKind::Block { statements, tail } = &f.body.kind else {
        return None;
    };
    let (last, before) = statements.split_last()?;
    let (_, value) = binding(last)?;
    let mut remaining = 128;
    let (index, update) = if matches!(value.kind, ExprKind::UpdateRecord { .. }) {
        if !small(value, &mut remaining, 1) {
            return None;
        }
        (before.len().checked_sub(1)?, value)
    } else {
        let ExprKind::Call { args, .. } = &tail.kind else {
            return None;
        };
        let [arg] = args.as_slice() else { return None };
        (before.len(), arg)
    };
    let ExprKind::UpdateRecord { base, fields } = &update.kind else {
        return None;
    };
    let ExprKind::Var(root) = &base.kind else {
        return None;
    };
    let (name, selection) = binding(&statements[index])?;
    let ExprKind::If {
        then_branch,
        else_branch,
        ..
    } = &selection.kind
    else {
        return None;
    };
    if name == root || !small(tail, &mut remaining, 1) {
        return None;
    }

    // Resolve only direct own parameters or an unambiguous local constructor
    // or factory. A shadowing name must not inherit an earlier binding's type.
    let mut owner = f
        .params
        .iter()
        .find(|p| &p.name == root && p.mode == ParamMode::Own)
        .map(|p| &p.ty);
    let mut builtin = !functions.contains_key("bytes_zeroed")
        && !f.params.iter().any(|p| p.name == "bytes_zeroed");
    let mut local_record = None;
    for statement in &statements[..index] {
        let (bound, init) = binding(statement)?;
        builtin &= bound != "bytes_zeroed";
        if bound == root {
            if local_record.is_some() || owner.is_some() {
                return None;
            }
            match &init.kind {
                ExprKind::ConstructRecord {
                    type_name,
                    type_arguments,
                    ..
                } if type_arguments.is_empty() => local_record = Some(type_name.as_str()),
                ExprKind::Call {
                    name,
                    type_arguments,
                    ..
                } if type_arguments.is_empty() => {
                    let sig = functions.get(name)?.as_ref()?;
                    if !sig.type_parameters.is_empty() {
                        return None;
                    }
                    owner = Some(&sig.result);
                }
                _ => return None,
            }
        }
    }
    let record = match owner {
        Some(Type::Named { name, arguments }) if arguments.is_empty() => name.as_str(),
        None => local_record?,
        _ => return None,
    };
    let bytes = records.get(record)?;
    let mut moved = None;
    for arm in [then_branch, else_branch] {
        let ExprKind::Block { statements, tail } = &arm.kind else {
            return None;
        };
        if !statements.is_empty() {
            return None;
        }
        match &tail.kind {
            ExprKind::Project { base, field, .. }
                if matches!(&base.kind,ExprKind::Var(n) if n==root)
                    && bytes.contains(field.as_str())
                    && fields.iter().filter(|f| &f.name == field).count() == 1 =>
            {
                if moved == Some(field) {
                    return None;
                }
                moved = Some(field);
            }
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } if builtin
                && name == "bytes_zeroed"
                && type_arguments.is_empty()
                && matches!(
                    args.as_slice(),
                    [Expr {
                        kind: ExprKind::Usize(_),
                        ..
                    }]
                ) => {}
            _ => return None,
        }
    }
    moved.map(|_| index)
}

fn distribute(body: &mut Expr, index: usize) {
    let ExprKind::Block { statements, tail } = &mut body.kind else {
        unreachable!()
    };
    let continuation = statements.split_off(index + 1);
    let mut bind = statements.pop().unwrap();
    let Statement::Let { value, .. } = &mut bind else {
        unreachable!()
    };
    let mut selection = take(value);
    let ExprKind::If {
        then_branch,
        else_branch,
        ..
    } = &mut selection.kind
    else {
        unreachable!()
    };
    let result = take(tail);
    selection.span = selection.span.merge(result.span);
    for arm in [then_branch, else_branch] {
        let ExprKind::Block { statements, tail } = &mut arm.kind else {
            unreachable!()
        };
        let mut local = bind.clone();
        let Statement::Let { value, .. } = &mut local else {
            unreachable!()
        };
        *value = take(tail);
        statements.push(local);
        statements.extend(continuation.iter().cloned());
        **tail = result.clone();
        arm.span = arm.span.merge(result.span);
    }
    **tail = selection;
}
