//! Conservative source-shape usage review, cross-checked against resolved identities.
use semaprax::ast::{ExprKind, Function, LetSyntax, Span, Statement, Type};
use semaprax::hir::{self, ResolvedExprKind, ResolvedFunction, ResolvedStatement, ResolvedType};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn analyze(
    f: &Function,
    resolved: Option<&ResolvedFunction>,
) -> Result<Vec<(&'static str, String, Span)>, &'static str> {
    let r = resolved.ok_or("unresolved_function")?;
    if f.params.len() != r.params.len() || !f.type_parameters.is_empty() {
        return Err("unsupported_signature");
    }
    let scalar = |t: &Type| {
        matches!(
            t,
            Type::I64
                | Type::I32
                | Type::U8
                | Type::Usize
                | Type::Bool
                | Type::Char
                | Type::F32
                | Type::F64
        )
    };
    if f.params.iter().any(|p| !scalar(&p.ty)) {
        return Err("unsupported_parameter");
    }
    let mut body_spans = BTreeSet::new();
    let mut contract_spans = BTreeSet::new();
    let mut mutable = BTreeMap::new();
    let mut supported = true;
    f.body.visit_all_nodes(&mut |expr| match &expr.kind {
        ExprKind::Var(_) => {
            body_spans.insert((expr.span.start, expr.span.end));
        }
        ExprKind::Block { statements, .. } => {
            for stmt in statements {
                match stmt {
                    Statement::Let {
                        syntax: LetSyntax::Authored,
                        mutable: true,
                        name,
                        name_span,
                        ..
                    } => {
                        mutable
                            .insert((name_span.start, name_span.end), (name.clone(), *name_span));
                    }
                    Statement::Let { .. }
                    | Statement::Assign { field: None, .. }
                    | Statement::While { .. } => {}
                    _ => supported = false,
                }
            }
        }
        ExprKind::Unary { .. }
        | ExprKind::Binary { .. }
        | ExprKind::If { .. }
        | ExprKind::Call { .. } => {}
        kind if super::scalar_literal(kind) => {}
        _ => supported = false,
    });
    for clause in f.requires.iter().chain(&f.ensures) {
        clause.visit_all_nodes(&mut |e| {
            if matches!(e.kind, ExprKind::Var(_)) {
                contract_spans.insert((e.span.start, e.span.end));
            }
        });
    }
    if !supported {
        return Err("unsupported_body");
    }
    let mut reads = BTreeSet::new();
    let mut contracts = BTreeSet::new();
    let mut assigned = BTreeSet::new();
    let mut bindings = BTreeMap::new();
    hir::function_value::walk(r, |e| {
        if let ResolvedExprKind::Place(place) = &e.kind {
            let pos = (e.span.start, e.span.end);
            if body_spans.contains(&pos) {
                reads.insert(place.root.clone());
            }
            if contract_spans.contains(&pos) {
                contracts.insert(place.root.clone());
            }
        }
        if let ResolvedExprKind::Block { statements, .. } = &e.kind {
            for stmt in statements {
                match stmt {
                    ResolvedStatement::Let {
                        binding,
                        mutable: true,
                        ..
                    } if mutable.contains_key(&(binding.span.start, binding.span.end))
                        && matches!(
                            binding.ty,
                            ResolvedType::I64
                                | ResolvedType::I32
                                | ResolvedType::U8
                                | ResolvedType::Usize
                                | ResolvedType::Bool
                                | ResolvedType::Char
                                | ResolvedType::F32
                                | ResolvedType::F64
                        ) =>
                    {
                        bindings.insert(binding.id.clone(), (binding.span.start, binding.span.end));
                    }
                    ResolvedStatement::Assign { binding, .. } => {
                        assigned.insert(binding.id.clone());
                    }
                    _ => {}
                }
            }
        }
    });
    let mut out = Vec::new();
    for (p, rp) in f.params.iter().zip(&r.params) {
        if !p.name.starts_with('_') && !reads.contains(&rp.id) {
            out.push((
                if contracts.contains(&rp.id) {
                    "SPX-LINT005"
                } else {
                    "SPX-LINT004"
                },
                p.name.clone(),
                p.span,
            ));
        }
    }
    if bindings.len() != mutable.len() {
        return Err("unsupported_binding");
    }
    for (id, key) in bindings {
        if !assigned.contains(&id) {
            if let Some((name, span)) = mutable.get(&key) {
                out.push(("SPX-LINT006", name.clone(), *span));
            }
        }
    }
    Ok(out)
}
