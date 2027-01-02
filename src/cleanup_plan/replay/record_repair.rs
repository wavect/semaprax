//! Reconstruct repair transfers from typed ownership history, independently
//! of the builder's flag state and of the proposed projection list.
use super::*;
use crate::hir::{DeclarationIndex, ResolvedFieldDeclaration, ResolvedFieldInitializer};

/// Full stable field paths, from the update root, of every missing owner.
/// A subtree moved as a whole is one path ending at that subtree.
type Holes = BTreeSet<Vec<DeclarationId>>;

/// Local to one expression skeleton walk. Only the body can move owners.
/// A projected move is necessary but never sufficient for a repair.
/// Recheck ownership once at the first possible use, including empty maps.
#[derive(Default)]
pub(super) struct History {
    projected: bool,
    holes: Option<BTreeMap<ExpressionId, Holes>>,
}

/// Iterative declaration-order walk of trusted record declarations. Admission
/// of the root bounds its depth and field count before a walk is started.
struct Walk<'a> {
    frames: Vec<std::slice::Iter<'a, ResolvedFieldDeclaration>>,
}

impl<'a> Walk<'a> {
    fn new(fields: &'a [ResolvedFieldDeclaration]) -> Self {
        Self {
            frames: vec![fields.iter()],
        }
    }

    fn advance(&mut self) -> Option<&'a ResolvedFieldDeclaration> {
        loop {
            if let Some(field) = self.frames.last_mut()?.next() {
                return Some(field);
            }
            self.frames.pop();
        }
    }

    /// Visit the fields of the record most recently returned by `advance`.
    fn enter(&mut self, fields: &'a [ResolvedFieldDeclaration]) {
        self.frames.push(fields.iter());
    }
}

/// Fields of a directly stored record.
fn child_record<'a>(
    declarations: &'a DeclarationIndex,
    ty: &ResolvedType,
) -> Option<&'a [ResolvedFieldDeclaration]> {
    match ty {
        ResolvedType::Nominal { declaration, .. } => declarations.record_fields(declaration),
        _ => None,
    }
}

/// Only a flat concrete instance can introduce a type parameter. Admission
/// guarantees that its replacement is a direct leaf, so substitution never
/// materializes a type tree or changes the depth of the walk.
fn is_buffer(root: &ResolvedType, field: &ResolvedType) -> Result<bool, Diagnostic> {
    if let (
        ResolvedType::Nominal {
            declaration,
            arguments,
        },
        ResolvedType::TypeParameter { .. },
    ) = (root, field)
    {
        return Ok(
            crate::hir::substitute_type(field, declaration, arguments)? == ResolvedType::Bytes
        );
    }
    Ok(*field == ResolvedType::Bytes)
}

/// Nested repair remains restricted to monomorphic trees.
fn repair_fields<'a>(
    declarations: &'a DeclarationIndex,
    ty: &ResolvedType,
) -> Option<&'a [ResolvedFieldDeclaration]> {
    if !crate::hir::is_repairable_update(declarations, ty) {
        return None;
    }
    child_record(declarations, ty)
}

/// Work to enter one nested record: the record and each field examined in it.
fn descent_work(
    function: &ResolvedFunction,
    fields: &[ResolvedFieldDeclaration],
) -> Result<usize, Diagnostic> {
    checked_skeleton_add(function, fields.len(), 1)
}

/// Bound the separate transfers of one repaired base on one path. Displaced
/// live leaves count too, and a missing leaf or subtree only lowers the work.
pub(super) fn transfer_work_upper(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    base: &ResolvedExpr,
    replacements: &[ResolvedFieldInitializer],
) -> Result<usize, Diagnostic> {
    if !matches!(&base.kind, ResolvedExprKind::Place(place) if place.projections.is_empty()) {
        return Ok(0);
    }
    let declarations = program.declarations();
    let Some(fields) = repair_fields(declarations, &base.ty) else {
        return Ok(0);
    };
    // A hole needs an owned replacement. Without one a nested base is intact.
    // The flat census predates this distinction and keeps its exact weight.
    if !replacements
        .iter()
        .any(|field| field.value.ownership == OwnershipMode::Own)
        && !crate::hir::is_flat_owned_byte_record(declarations, &base.ty)
    {
        return Ok(0);
    }
    // One insertion per replacement and at most one coverage lookup per
    // owned leaf. Each missing subtree accounts for at least one such leaf.
    let mut weight = replacements.len();
    let mut walk = Walk::new(fields);
    while let Some(field) = walk.advance() {
        if matches!(field.ty, ResolvedType::TypeParameter { .. }) {
            weight = checked_skeleton_add(function, weight, 1)?;
        }
        let buffer = is_buffer(&base.ty, &field.ty)?;
        if buffer || child_record(declarations, &field.ty).is_some() {
            // Clone and push the next key, then look up its full path.
            weight = checked_skeleton_add(function, weight, walk.frames.len() + 2)?;
        }
        if buffer {
            weight = checked_skeleton_add(function, weight, 1)?;
            // Clone both places and the site, then push one observation. Each
            // path component is cloned and pushed once into both places.
            let transfer = checked_skeleton_add(
                function,
                checked_skeleton_mul(function, walk.frames.len(), 4)?,
                4,
            )?;
            weight = checked_skeleton_add(function, weight, transfer)?;
        } else if let Some(children) = child_record(declarations, &field.ty) {
            weight = checked_skeleton_add(function, weight, descent_work(function, children)?)?;
            walk.enter(children);
        }
    }
    Ok(weight)
}

impl History {
    /// The caller has already established an owned place that needs cleanup.
    pub(super) fn observe(&mut self, expression: &ResolvedExpr, place: &crate::hir::Place) {
        self.projected |= !place.projections.is_empty()
            && match &expression.ty {
                ResolvedType::Bytes => true,
                ResolvedType::Nominal { arguments, .. } => arguments.is_empty(),
                _ => false,
            };
    }

    pub(super) fn stage(
        &mut self,
        program: &dyn crate::cleanup::ReplayContext,
        (base, replacements): (&ResolvedExpr, &[ResolvedFieldInitializer]),
        source: CleanupPlace,
        staged: &CleanupPlace,
        path: &mut ExprSkeletonPath,
        work: &mut SkeletonWork<'_, '_>,
    ) -> Result<(), Diagnostic> {
        let function = work.function;
        if let Some((fields, holes)) = self.moved_fields(program, function, base)? {
            let mut covered = BTreeSet::new();
            for init in replacements {
                work.charge(1, "repair replacement insertion")?;
                work.budget
                    .reserve_btree_node::<&DeclarationId, ()>(function, "repair replacements")?;
                if !covered.insert(&init.field) {
                    return Err(replay_error(function, "duplicate record repair field"));
                }
            }
            for hole in holes {
                work.charge(1, "repair replacement lookup")?;
                let Some(direct) = hole.first() else {
                    return Err(replay_error(
                        function,
                        "an update cannot repair a whole root",
                    ));
                };
                if !covered.contains(direct) {
                    return Err(replay_error(function, "uncovered move in record repair"));
                }
            }
            return stage_live_leaves(
                program.declarations(),
                base,
                fields,
                holes,
                (&source, staged),
                path,
                work,
            );
        }
        let at = work.clone_owned(&base.id, "update base expression clone")?;
        let destination = work.clone_owned(staged, "update base destination clone")?;
        work.push_observation(
            path,
            SkeletonObservation::Transfer {
                at,
                source,
                destination,
            },
            "update base transfer",
        )
    }

    fn moved_fields<'a>(
        &'a mut self,
        program: &'a dyn crate::cleanup::ReplayContext,
        function: &ResolvedFunction,
        base: &ResolvedExpr,
    ) -> Result<Option<(&'a [ResolvedFieldDeclaration], &'a Holes)>, Diagnostic> {
        if !self.projected
            || !matches!(&base.kind, ResolvedExprKind::Place(place) if place.projections.is_empty())
            || self
                .holes
                .as_ref()
                .is_some_and(|holes| !holes.contains_key(&base.id))
        {
            return Ok(None);
        }
        let Some(fields) = repair_fields(program.declarations(), &base.ty) else {
            return Ok(None);
        };
        let holes = match &mut self.holes {
            Some(holes) => holes,
            slot @ None => slot.insert(match program.full_program() {
                Some(full) => crate::hir::record_update_holes(full, function)?,
                // A detached replay can authenticate only a complete base.
                None => BTreeMap::new(),
            }),
        };
        Ok(holes.get(&base.id).map(|missing| (fields, missing)))
    }
}

/// Stage every remaining buffer under its full path, in recursive declaration
/// order. A hole removes exactly its own leaf or subtree, never a live sibling.
fn stage_live_leaves(
    declarations: &DeclarationIndex,
    base: &ResolvedExpr,
    fields: &[ResolvedFieldDeclaration],
    holes: &Holes,
    (source, staged): (&CleanupPlace, &CleanupPlace),
    path: &mut ExprSkeletonPath,
    work: &mut SkeletonWork<'_, '_>,
) -> Result<(), Diagnostic> {
    let function = work.function;
    let mut matched = 0usize;
    let mut key = Vec::new();
    let mut walk = Walk { frames: Vec::new() };
    work.budget
        .reserve_vec(function, &mut walk.frames, 1, "repair root cursor")?;
    walk.enter(fields);
    while let Some(field) = walk.advance() {
        let children = child_record(declarations, &field.ty);
        if matches!(field.ty, ResolvedType::TypeParameter { .. }) {
            work.charge(1, "repair field substitution")?;
        }
        if !is_buffer(&base.ty, &field.ty)? && children.is_none() {
            continue;
        }
        // Reuse the common prefix. A moved subtree prunes its entire
        // branch, so no child lookup can see an absent ancestor.
        key.truncate(walk.frames.len() - 1);
        work.budget
            .reserve_vec(function, &mut key, 1, "repair lookup key")?;
        work.charge(1 + walk.frames.len(), "repair key push and lookup")?;
        key.push(work.clone_owned(&field.id, "repair lookup component")?);
        if holes.contains(key.as_slice()) {
            matched += 1;
            continue;
        }
        if let Some(children) = children {
            work.charge(
                descent_work(function, children)?,
                "repair nested record visit",
            )?;
            work.budget
                .reserve_vec(function, &mut walk.frames, 1, "repair nested cursor")?;
            walk.enter(children);
            continue;
        }
        let mut from = work.clone_owned(source, "repair source clone")?;
        let mut to = work.clone_owned(staged, "repair destination clone")?;
        for place in [&mut from, &mut to] {
            work.budget.reserve_vec(
                function,
                &mut place.projections,
                key.len(),
                "repair field projection slots",
            )?;
            for component in &key {
                let projection = work.clone_owned(component, "repair field clone")?;
                work.charge(1, "repair field projection push")?;
                note_skeleton_materialization();
                place.projections.push(projection);
            }
        }
        let at = work.clone_owned(&base.id, "repair expression clone")?;
        work.push_observation(
            path,
            SkeletonObservation::Transfer {
                at,
                source: from,
                destination: to,
            },
            "repair live field transfer",
        )?;
    }
    // An unknown path, or one below another hole, is not ownership evidence.
    if matched != holes.len() {
        return Err(replay_error(
            function,
            "record repair has a missing path outside its field inventory",
        ));
    }
    Ok(())
}
