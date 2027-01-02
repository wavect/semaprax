//! Source tasks have ordinary lexical value identities. Never trust a cached
//! task bit to authorize dispatch or bypass ordinary call and place validation.
use super::*;

/// `scope` holds the bindings live where the task scope begins.
pub(super) fn authenticate(
    validator: &HirValidator<'_>,
    function: &FunctionExecutionId,
    expression: &ResolvedExpr,
    statements: &[ResolvedStatement],
    tail: &ResolvedExpr,
    scope: &dyn ScopeRead,
) -> Result<(), Diagnostic> {
    check(
        validator,
        expression,
        statements,
        tail,
        Some(scope),
        matches!(function, FunctionExecutionId::Monomorphic(_)),
    )
}

/// A generic body lacks entry bindings to authenticate record transfers
/// and the view origins needed to mix borrowing with moves.
pub(super) fn authenticate_template(
    validator: &HirValidator<'_>,
    expression: &ResolvedExpr,
    statements: &[ResolvedStatement],
    tail: &ResolvedExpr,
) -> Result<(), Diagnostic> {
    check(validator, expression, statements, tail, None, false)
}

fn check(
    validator: &HirValidator<'_>,
    expression: &ResolvedExpr,
    statements: &[ResolvedStatement],
    tail: &ResolvedExpr,
    scope: Option<&dyn ScopeRead>,
    ordinary_caller: bool,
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
    // A pure scope may both borrow byte views and move byte owners only when
    // their places are proven disjoint, which is checked after every row.
    let mut viewed = BTreeSet::new();
    let mut moved = BTreeSet::<(&ValueId, &[PlaceProjection])>::new();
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
        if let Some(captures) = captured(validator, target) {
            let ResolvedStatement::Let { binding, value, .. } = statement else {
                return Err(invalid());
            };
            if args.len() != target.params.len() || args.len() > 8 {
                return Err(invalid());
            }
            for (position, (arg, param)) in args.iter().zip(&target.params).enumerate() {
                if !captures
                    .iter()
                    .any(|(capture_index, _, _)| *capture_index == position)
                    && (arg.ty != param.ty || !scalar_argument(arg, &results, index))
                {
                    return Err(invalid());
                }
            }
            for (capture_index, mode, parameter) in captures {
                let argument = &args[capture_index];
                let ResolvedExprKind::Place(place) = &argument.kind else {
                    return Err(invalid());
                };
                // Only a move may name a place below its root, and only through
                // record fields. The path grants nothing: ordinary place
                // validation still derives the place type from the root binding
                // and applies every move and loan rule to the exact path.
                let projected = match mode {
                    Capture::Shared => place.projections.is_empty(),
                    Capture::Moved | Capture::Record => place
                        .projections
                        .iter()
                        .all(|step| matches!(step, PlaceProjection::Field(_))),
                };
                if !type_arguments.is_empty()
                    || target.yields.is_some()
                    || value.ty != ResolvedType::I64
                    || value.ownership != OwnershipMode::Value
                    || binding.ty != ResolvedType::I64
                    || binding.ownership != OwnershipMode::Value
                    || argument.ty != parameter.ty
                    || argument.ownership != parameter.ownership
                    || !projected
                    || results.contains_key(&place.root)
                    || (mode == Capture::Record
                        && !(ordinary_caller
                            && validator
                                .program
                                .declarations
                                .type_parameters(&target.id)
                                .is_none_or(|parameters| parameters.is_empty())
                            && owned_record(validator, scope, place, parameter)))
                {
                    return Err(invalid());
                }
                if mode == Capture::Shared {
                    viewed.insert(&place.root);
                    continue;
                }
                // A record move takes every leaf below its path, so a parent and
                // its child conflict in either order, as do two equal paths.
                // `moved` spans all rows and the earlier arguments of this one.
                let path = place.projections.as_slice();
                if moved
                    .iter()
                    .any(|(root, other)| **root == place.root && overlaps(other, path))
                {
                    return Err(invalid());
                }
                moved.insert((&place.root, path));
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
        for (arg, param) in args.iter().zip(&target.params) {
            if arg.ty != param.ty || !scalar_argument(arg, &results, index) {
                return Err(invalid());
            }
        }
    }
    if !viewed.is_empty()
        && !moved.is_empty()
        && !viewed
            .iter()
            .all(|view| separate_origin(validator, scope, view, &moved, expression.span))
    {
        return Err(invalid());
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

/// A scalar task argument is a literal or an unprojected place. Task results
/// are available only after their defining row; ordinary validation rechecks
/// the place's actual type and binding.
fn scalar_argument(arg: &ResolvedExpr, results: &BTreeMap<&ValueId, usize>, index: usize) -> bool {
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
    allowed && arg.ownership == OwnershipMode::Value && is_scalar_resolved_type(&arg.ty)
}

/// An alias or range keeps its entire backing place. Recheck that place
/// at entry, before a last read can release a loan. Ordinary validation
/// still checks the moves and loans of every row.
fn separate_origin(
    validator: &HirValidator<'_>,
    scope: Option<&dyn ScopeRead>,
    view: &ValueId,
    moved: &BTreeSet<(&ValueId, &[PlaceProjection])>,
    span: crate::ast::Span,
) -> bool {
    let (Some(scope), Some(origin)) = (scope, validator.byte_slice_aliases.get(view)) else {
        return false;
    };
    // Whole-buffer views also allow borrowed storage in ordinary calls.
    // Mixed scopes require an owned root even in that case.
    scope
        .get(&origin.root)
        .is_some_and(|owner| owner.ownership == OwnershipMode::Own)
        && validator
            .validate_byte_view_place(crate::byte_ops::ByteOp::BytesAsSlice, origin, span, scope)
            .is_ok()
        && moved
            .iter()
            .all(|(root, path)| **root != origin.root || !overlaps(path, &origin.projections))
}

/// Whether two paths below one root share storage: they are equal or either
/// is a prefix of the other.
fn overlaps(left: &[PlaceProjection], right: &[PlaceProjection]) -> bool {
    left.starts_with(right) || right.starts_with(left)
}

/// Rederive a moved record from the binding live at scope entry. The root must
/// be a directly owned byte record, and its declared fields must lead to
/// exactly the record the callee takes, with every leaf still live. A
/// monomorphic root may give up a complete subtree. A concrete generic root
/// must be flat after substitution and moves only as a whole, so its
/// declaration and ordered type arguments must equal the callee's.
/// The types cached on the argument are not evidence. A generic body has no
/// entry bindings here, so it cannot move a record into a task.
fn owned_record(
    validator: &HirValidator<'_>,
    scope: Option<&dyn ScopeRead>,
    place: &Place,
    parameter: &ResolvedParam,
) -> bool {
    let Some(root) = scope.and_then(|scope| scope.get(&place.root)) else {
        return false;
    };
    let ResolvedType::Nominal { arguments, .. } = &root.ty else {
        return false;
    };
    root.ownership == OwnershipMode::Own
        && (arguments.is_empty() || (place.projections.is_empty() && root.ty == parameter.ty))
        && crate::hir::is_repairable_update(&validator.program.declarations, &root.ty)
        && HirValidator::place_availability(root, &place.projections) == Availability::Available
        && validator
            .resolve_place(place, root)
            .is_ok_and(|(ty, ownership)| ty == parameter.ty && ownership == OwnershipMode::Own)
}

/// How a scalar-result task takes one outer byte value it names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capture {
    /// `borrow Slice<u8>`: an immutable view. Tasks may repeat or overlap it.
    Shared,
    /// `own Bytes`: the ordinary call takes the owner, so one argument names it.
    /// The owner is a whole binding or one leaf under a record-field path,
    /// and a scope names each exact `(root, path)` at most once.
    Moved,
    /// `own R` for an owned byte record `R`. If `R` is monomorphic, the
    /// ordinary call takes a whole binding or one complete record subtree
    /// under a record-field path. If `R` is a flat concrete generic instance,
    /// it takes a whole binding only. No other move in the scope may overlap
    /// that path.
    Record,
}

/// A pure i64 task may take one or more owners or one or more immutable views,
/// but never both, alongside value scalars. The caller checks that all owners
/// are disjoint. This grants no worker dispatch.
fn captured<'a>(
    validator: &HirValidator<'_>,
    target: &'a ResolvedFunction,
) -> Option<Vec<(usize, Capture, &'a ResolvedParam)>> {
    if !target.effects.is_empty()
        || target.return_type != ResolvedType::I64
        || target.params.is_empty()
        || target.params.len() > 8
    {
        return None;
    }
    let mut captures: Vec<(usize, Capture, &'a ResolvedParam)> = Vec::new();
    for (index, parameter) in target.params.iter().enumerate() {
        let mode = match (parameter.ownership, &parameter.ty) {
            (OwnershipMode::Borrow, ResolvedType::SliceU8) => Some(Capture::Shared),
            (OwnershipMode::Own, ResolvedType::Bytes) => Some(Capture::Moved),
            (OwnershipMode::Own, ty)
                if crate::hir::is_repairable_update(&validator.program.declarations, ty) =>
            {
                Some(Capture::Record)
            }
            (OwnershipMode::Value, ty) if is_scalar_resolved_type(ty) => None,
            _ => return None,
        };
        if let Some(mode) = mode {
            if captures
                .iter()
                .any(|(_, other, _)| (*other == Capture::Shared) != (mode == Capture::Shared))
            {
                return None;
            }
            captures.push((index, mode, parameter));
        }
    }
    (!captures.is_empty()).then_some(captures)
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

/// A linear chain of 2 through 32 pure single-argument calls. The first
/// takes an owned `Bytes` place from outside the scope, each later one takes
/// exactly the result before it, and all but the last return owned `Bytes`.
/// The last returns the `i64` that `join` names. No result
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
    if !(2..=32).contains(&statements.len()) {
        return false;
    }
    let last = statements.len() - 1;
    whole(expression, &ResolvedType::I64, OwnershipMode::Value)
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
