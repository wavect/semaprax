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
    let mut owned = false;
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
            || binding.ty != value.ty
        {
            return Err(invalid());
        }
        owned |= binding.ownership != OwnershipMode::Value || !is_scalar_resolved_type(&binding.ty);
    }
    if owned {
        // A scope with any result that is not a Copy scalar is the owned chain
        // in full or it is refused; the scalar rules below never see it.
        return if owned_chain(validator, expression, statements, tail, &results) {
            Ok(())
        } else {
            Err(invalid())
        };
    }
    // A scope is pure in every row or an HTTP scope in every row.
    let mut http = None;
    // A pure scope captures shared byte views or moves byte owners, never both.
    let mut capture = None;
    let mut moved = BTreeSet::new();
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
        let effectful = !target.effects.is_empty();
        if *http.get_or_insert(effectful) != effectful {
            return Err(invalid());
        }
        if effectful {
            if http_row(target.effects.as_slice())
                && type_arguments.is_empty()
                && args.is_empty()
                && target.params.is_empty()
                && target.yields.is_none()
                && target.return_type == ResolvedType::Bool
                && statement.value().ty == ResolvedType::Bool
                && statement.value().ownership == OwnershipMode::Value
            {
                continue;
            }
            return Err(invalid());
        }
        if let Some(mode) = captured(target) {
            let ([argument], ResolvedStatement::Let { binding, value, .. }) =
                (args.as_slice(), statement)
            else {
                return Err(invalid());
            };
            let (ty, ownership) = mode.signature();
            let ResolvedExprKind::Place(place) = &argument.kind else {
                return Err(invalid());
            };
            // Only a move may name a leaf below its root, and only through
            // record fields. The path grants nothing: ordinary place
            // validation still derives the leaf type from the root binding
            // and applies every move and loan rule to the exact path.
            let projected = match mode {
                Capture::Shared => place.projections.is_empty(),
                Capture::Moved => place
                    .projections
                    .iter()
                    .all(|step| matches!(step, PlaceProjection::Field(_))),
            };
            if !type_arguments.is_empty()
                || target.yields.is_some()
                || *capture.get_or_insert(mode) != mode
                || value.ty != ResolvedType::I64
                || value.ownership != OwnershipMode::Value
                || binding.ty != ResolvedType::I64
                || binding.ownership != OwnershipMode::Value
                || argument.ty != ty
                || argument.ownership != ownership
                || !projected
                || results.contains_key(&place.root)
                || (mode == Capture::Moved
                    && !moved.insert((&place.root, place.projections.as_slice())))
            {
                return Err(invalid());
            }
            continue;
        }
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

/// How a scalar-result task reads the one outer byte value it names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capture {
    /// `borrow Slice<u8>`: an immutable view. Tasks may repeat or overlap it.
    Shared,
    /// `own Bytes`: the ordinary call takes the owner, so one task names it.
    /// The owner is a whole binding or one leaf under a record-field path,
    /// and a scope names each exact `(root, path)` at most once.
    Moved,
}

impl Capture {
    fn signature(self) -> (ResolvedType, OwnershipMode) {
        match self {
            Self::Shared => (ResolvedType::SliceU8, OwnershipMode::Borrow),
            Self::Moved => (ResolvedType::Bytes, OwnershipMode::Own),
        }
    }
}

/// The capture mode of a pure target whose whole signature is one captured
/// byte value returning `i64`. Any other target keeps the scalar rules. This
/// admits a source-order call only: no backend may run it on a worker, and
/// ordinary call validation still checks the owner and every loan.
fn captured(target: &ResolvedFunction) -> Option<Capture> {
    let [parameter] = target.params.as_slice() else {
        return None;
    };
    if !target.effects.is_empty() || target.return_type != ResolvedType::I64 {
        return None;
    }
    [Capture::Shared, Capture::Moved].into_iter().find(|mode| {
        let (ty, ownership) = mode.signature();
        parameter.ty == ty && parameter.ownership == ownership
    })
}

/// The one effect row a task target may declare: `network.http`, alone or
/// beside the provider mode that restricts it. Such a target takes nothing
/// and returns `bool`, so its rows are independent and `join` may name any.
/// This admits the shape only. Ordinary call validation still checks the
/// caller's effects, and no backend may run these calls on a worker.
fn http_row(effects: &[String]) -> bool {
    let http = crate::network_io_ops::NETWORK_HTTP_EFFECT;
    effects.iter().any(|effect| effect == http)
        && effects.iter().all(|effect| {
            effect == http || effect == crate::source_verify::provider_mode::HTTP_RECORDED
        })
}

/// The one task scope that moves an owner: three pure single-argument calls
/// in a line. The first takes an owned `Bytes` place from outside the scope,
/// each later one takes exactly the result before it, the first two return
/// owned `Bytes` and the last returns the `i64` that `join` names. No result
/// is borrowed, projected, read twice or published while it owns storage.
/// `results` maps every binding of the scope to its position.
fn owned_chain(
    validator: &HirValidator<'_>,
    expression: &ResolvedExpr,
    statements: &[ResolvedStatement],
    tail: &ResolvedExpr,
    results: &BTreeMap<&ValueId, usize>,
) -> bool {
    let whole = |expr: &ResolvedExpr, ty: &ResolvedType, ownership: OwnershipMode| {
        expr.ty == *ty && expr.ownership == ownership
    };
    let root = |expr: &ResolvedExpr| match &expr.kind {
        ResolvedExprKind::Place(place) if place.projections.is_empty() => {
            Some(results.get(&place.root).copied())
        }
        _ => None,
    };
    let last = 2;
    statements.len() == last + 1
        && whole(expression, &ResolvedType::I64, OwnershipMode::Value)
        && whole(tail, &ResolvedType::I64, OwnershipMode::Value)
        && root(tail) == Some(Some(last))
        && statements.iter().enumerate().all(|(index, statement)| {
            let ResolvedStatement::Let {
                task: true,
                mutable: false,
                binding,
                value,
                ..
            } = statement
            else {
                return false;
            };
            let ResolvedExprKind::Call {
                callee,
                type_arguments,
                instance: None,
                args,
            } = &value.kind
            else {
                return false;
            };
            let ([argument], Some(target)) = (args.as_slice(), validator.functions.get(callee))
            else {
                return false;
            };
            let (result, ownership) = if index == last {
                (ResolvedType::I64, OwnershipMode::Value)
            } else {
                (ResolvedType::Bytes, OwnershipMode::Own)
            };
            type_arguments.is_empty()
                && target.effects.is_empty()
                && target.yields.is_none()
                && target.return_type == result
                && matches!(target.params.as_slice(), [parameter]
                    if parameter.ownership == OwnershipMode::Own
                        && parameter.ty == ResolvedType::Bytes)
                && whole(value, &result, ownership)
                && binding.ty == result
                && binding.ownership == ownership
                && results.get(&binding.id) == Some(&index)
                && whole(argument, &ResolvedType::Bytes, OwnershipMode::Own)
                && root(argument) == Some(index.checked_sub(1))
        })
}
