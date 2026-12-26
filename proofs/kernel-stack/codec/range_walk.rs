//! Independent body inventory for the closed scalar range replay.
//! Input is resolved HIR. This checks the subset and its identity links,
//! without recomputing the resolver's typing or ownership judgments.
use semaprax::hir::{
    ResolvedBinding, ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedStatement as S,
    ResolvedType as T,
};
use std::collections::{HashMap, HashSet};

pub fn walk(f: &ResolvedFunction) -> Result<Vec<&ResolvedExpr>, String> {
    if !f.params.is_empty() || !f.requires.is_empty() || !f.ensures.is_empty() {
        return Err("parameters and contracts are outside this replay".into());
    }
    if f.id.as_str().is_empty() || f.result_id.as_str().is_empty() {
        return Err("empty function or result identity".into());
    }

    // Only the initializer's completion makes its binding visible. Restore
    // scope after the tail, but remember IDs even across disjoint blocks.
    enum Visit<'a> {
        Expr(&'a ResolvedExpr),
        Statement(&'a S),
        Define(&'a ResolvedBinding, bool),
        Leave(usize),
    }
    use Visit::*;
    let mut pending = vec![Expr(&f.body)];
    let mut expressions = Vec::new();
    let mut seen = HashSet::new();
    let mut defined = HashSet::from([f.result_id.as_str()]);
    let mut active: HashMap<&str, (&T, bool)> = HashMap::new();
    let mut scope: Vec<&str> = Vec::new();
    while let Some(next) = pending.pop() {
        match next {
            Leave(base) => {
                for id in scope.drain(base..) {
                    active.remove(id);
                }
            }
            Define(binding, mutable) => {
                let id = binding.id.as_str();
                if id.is_empty() || !defined.insert(id) {
                    return Err(format!("empty or repeated value identity: {id}"));
                }
                active.insert(id, (&binding.ty, mutable));
                scope.push(id);
            }
            Statement(statement) => match statement {
                S::Let {
                    binding,
                    value,
                    mutable,
                    ..
                } if binding.ty == value.ty => {
                    pending.push(Define(binding, *mutable));
                    pending.push(Expr(value));
                }
                S::Assign {
                    binding,
                    field: None,
                    value,
                    ..
                } => {
                    let id = binding.id.as_str();
                    if active.get(id) != Some(&(&binding.ty, true)) || binding.ty != value.ty {
                        return Err(format!("invalid assignment target: {id}"));
                    }
                    pending.push(Expr(value));
                }
                S::CopyDiscard { value, .. } => pending.push(Expr(value)),
                S::While { condition, body, .. } | S::LexicalWhile { condition, body, .. } => {
                    pending.push(Expr(body));
                    pending.push(Expr(condition));
                }
                _ => return Err("unsupported statement".into()),
            },
            Expr(expr) => {
                let id = expr.id.as_str();
                if id.is_empty() || !seen.insert(id) {
                    return Err(format!("empty or repeated expression identity: {id}"));
                }
                if !matches!(expr.ty, T::I64 | T::Usize | T::Bool) {
                    return Err(format!("unsupported expression type: {id}"));
                }
                expressions.push(expr);
                match &expr.kind {
                    E::Int(_) | E::Usize(_) | E::Bool(_) => {}
                    E::Place(place) if place.projections.is_empty() => {
                        let root = place.root.as_str();
                        if !matches!(active.get(root), Some((ty, _)) if *ty == &expr.ty) {
                            return Err(format!("unresolved or mistyped local: {root}"));
                        }
                    }
                    E::Unary { value, .. } => pending.push(Expr(value)),
                    E::Binary { left, right, .. } => {
                        pending.push(Expr(right));
                        pending.push(Expr(left));
                    }
                    E::If {
                        condition,
                        then_branch,
                        else_branch,
                    } => {
                        pending.push(Expr(else_branch));
                        pending.push(Expr(then_branch));
                        pending.push(Expr(condition));
                    }
                    E::Block { statements, tail } => {
                        pending.push(Leave(scope.len()));
                        pending.push(Expr(tail));
                        pending.extend(statements.iter().rev().map(Statement));
                    }
                    _ => return Err(format!("unsupported expression: {id}")),
                }
            }
        }
    }
    Ok(expressions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main_body(body: &str) -> ResolvedFunction {
        let source = format!("module test.walk;\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n");
        let program = semaprax::parse(&source, "walk.spx").unwrap();
        semaprax::hir::resolve(&program).unwrap().functions.remove(0)
    }

    #[test]
    fn rejects_duplicate_ids_and_missing_store_targets() {
        let original = main_body("let mut x = 1; let y = 2; x = y; x");
        assert_eq!(walk(&original).unwrap().len(), 5);
        for change in 0..3 {
            let mut f = original.clone();
            let E::Block { statements, tail } = &mut f.body.kind else {
                panic!()
            };
            let [
                S::Let { binding: x, value, .. },
                S::Let { binding: y, .. },
                S::Assign { binding, .. },
            ] = statements.as_mut_slice() else {
                panic!()
            };
            match change {
                0 => tail.id = value.id.clone(),
                1 => y.id = x.id.clone(),
                _ => binding.id = f.result_id.clone(),
            }
            let error = walk(&f).unwrap_err();
            let reasons = ["expression identity", "value identity", "assignment target"];
            assert!(error.contains(reasons[change]), "{error}");
        }
    }

    #[test]
    fn nested_local_does_not_escape_its_block() {
        let mut f = main_body("let outer = { let inner = 2; inner }; outer");
        assert!(walk(&f).is_ok());
        let E::Block { statements, tail } = &mut f.body.kind else {
            panic!()
        };
        let E::Block { tail: inner, .. } = &statements[0].value().kind else {
            panic!()
        };
        tail.kind = inner.kind.clone();
        assert!(walk(&f).is_err());
    }
}
