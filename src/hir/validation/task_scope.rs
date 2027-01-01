//! Source tasks have ordinary lexical value identities. Never trust a cached
//! task bit to authorize dispatch or bypass ordinary call and place validation.
use super::*;

pub(super) fn authenticate(
    validator: &HirValidator<'_>,
    expression: &ResolvedExpr,
    statements: &[ResolvedStatement],
    tail: &ResolvedExpr,
) -> Result<(), Diagnostic> {
    if !statements
        .iter()
        .any(|s| matches!(s, ResolvedStatement::Let { task: true, .. }))
    {
        return Ok(());
    }
    let invalid = || hir_error("invalid lexical task scope");
    if !matches!(expression.kind, ResolvedExprKind::Block { .. }) || statements.len() > 32 {
        return Err(invalid());
    }
    let mut names = BTreeSet::new();
    let mut results = BTreeMap::new();
    for (index, statement) in statements.iter().enumerate() {
        let ResolvedStatement::Let {
            task: true,
            mutable: false,
            binding,
            value,
            ..
        } = statement
        else {
            return Err(invalid());
        };
        if binding.name.is_empty()
            || !names.insert(&binding.name)
            || results.insert(&binding.id, index).is_some()
            || binding.ownership != OwnershipMode::Value
            || binding.ty != value.ty
            || !is_scalar_resolved_type(&binding.ty)
        {
            return Err(invalid());
        }
    }
    for (index, statement) in statements.iter().enumerate() {
        let ResolvedExprKind::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } = &statement.value().kind
        else {
            return Err(invalid());
        };
        let target = validator.functions.get(callee).ok_or_else(invalid)?;
        if !type_arguments.is_empty()
            || !target.effects.is_empty()
            || target.yields.is_some()
            || !is_scalar_resolved_type(&target.return_type)
            || target.params.len() != args.len()
            || args.len() > 8
            || target
                .params
                .iter()
                .any(|p| p.ownership != OwnershipMode::Value || !is_scalar_resolved_type(&p.ty))
        {
            return Err(invalid());
        }
        for arg in args {
            use ResolvedExprKind as E;
            let allowed = match &arg.kind {
                E::Place(place) => {
                    place.projections.is_empty()
                        && results
                            .get(&place.root)
                            .is_none_or(|source| *source < index)
                }
                E::Int(_)
                | E::Int32(_)
                | E::Uint8(_)
                | E::Usize(_)
                | E::Char(_)
                | E::Float32(_)
                | E::Float64(_)
                | E::Bool(_) => true,
                _ => false,
            };
            if !allowed
                || arg.ownership != OwnershipMode::Value
                || !is_scalar_resolved_type(&arg.ty)
            {
                return Err(invalid());
            }
        }
    }
    match &tail.kind {
        ResolvedExprKind::Place(place)
            if place.projections.is_empty() && results.contains_key(&place.root) =>
        {
            Ok(())
        }
        _ => Err(invalid()),
    }
}
