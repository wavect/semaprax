//! Reconstruct repair transfers from typed ownership history, independently
//! of the builder's flag state and of the proposed projection list.
use super::*;

pub(super) fn stage(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    base: &ResolvedExpr,
    source: CleanupPlace,
    staged: &CleanupPlace,
    path: &mut ExprSkeletonPath,
    work: &mut SkeletonWork<'_, '_>,
) -> Result<(), Diagnostic> {
    // A proposed whole transfer must still pass ordinary replay, including
    // the all-source-leaves-live check. Detached views lacking a complete
    // ownership context can likewise authenticate only that existing form.
    if let Some((declaration, holes)) = moved_fields(program, function, base, &source, staged)? {
        let fields = program
            .declarations()
            .record_fields(declaration)
            .ok_or_else(|| replay_error(function, "record repair has no field inventory"))?;
        for field in fields {
            if field.ty != ResolvedType::Bytes || holes.contains(&field.id) {
                continue;
            }
            let mut from = work.clone_owned(&source, "repair source clone")?;
            let mut to = work.clone_owned(staged, "repair destination clone")?;
            for place in [&mut from, &mut to] {
                let projection = work.clone_owned(&field.id, "repair field clone")?;
                work.charge(1, "repair field projection push")?;
                note_skeleton_materialization();
                place.projections.push(projection);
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
        return Ok(());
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
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    base: &'a ResolvedExpr,
    source: &CleanupPlace,
    staged: &CleanupPlace,
) -> Result<Option<(&'a DeclarationId, BTreeSet<DeclarationId>)>, Diagnostic> {
    let (
        Some(program),
        ResolvedExprKind::Place(place),
        ResolvedType::Nominal {
            declaration,
            arguments,
        },
    ) = (program.full_program(), &base.kind, &base.ty)
    else {
        return Ok(None);
    };
    if !place.projections.is_empty()
        || !arguments.is_empty()
        || !crate::hir::is_flat_owned_byte_record(&program.declarations, &base.ty)
        || function
            .cleanup_plan
            .blocks
            .iter()
            .flat_map(|block| &block.transitions)
            .any(|event| {
                matches!(event, CleanupTransition::Transfer { at, source: from, destination }
                if at == &base.id && from == source && destination == staged)
            })
    {
        return Ok(None);
    }
    Ok(crate::hir::record_update_holes(program, function)?
        .remove(&base.id)
        .filter(|holes| !holes.is_empty())
        .map(|holes| (declaration, holes)))
}
