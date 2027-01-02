//! Reconstruct repair transfers from typed ownership history, independently
//! of the builder's flag state and of the proposed projection list.
use super::*;

/// Local to one expression skeleton walk. Only the body can move owners.
/// A projected byte move is necessary but never sufficient for a repair.
/// Recheck ownership once at the first possible use, including empty maps.
#[derive(Default)]
pub(super) struct History {
    projected: bool,
    holes: Option<BTreeMap<ExpressionId, BTreeSet<DeclarationId>>>,
}

impl History {
    pub(super) fn observe(&mut self, expression: &ResolvedExpr, place: &crate::hir::Place) {
        self.projected |= expression.ty == ResolvedType::Bytes && place.projections.len() == 1;
    }

    pub(super) fn stage(
        &mut self,
        program: &dyn crate::cleanup::ReplayContext,
        base: &ResolvedExpr,
        source: CleanupPlace,
        staged: &CleanupPlace,
        path: &mut ExprSkeletonPath,
        work: &mut SkeletonWork<'_, '_>,
    ) -> Result<(), Diagnostic> {
        let function = work.function;
        if let Some((declaration, holes)) = self.moved_fields(program, function, base)? {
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
        &'a mut self,
        program: &dyn crate::cleanup::ReplayContext,
        function: &ResolvedFunction,
        base: &'a ResolvedExpr,
    ) -> Result<Option<(&'a DeclarationId, &'a BTreeSet<DeclarationId>)>, Diagnostic> {
        if !self.projected {
            return Ok(None);
        }
        let (
            ResolvedExprKind::Place(place),
            ResolvedType::Nominal {
                declaration,
                arguments,
            },
        ) = (&base.kind, &base.ty)
        else {
            return Ok(None);
        };
        if !place.projections.is_empty()
            || !arguments.is_empty()
            || !crate::hir::is_flat_owned_byte_record(program.declarations(), &base.ty)
        {
            return Ok(None);
        }
        let holes = match &mut self.holes {
            Some(holes) => holes,
            slot @ None => slot.insert(match program.full_program() {
                Some(full) => crate::hir::record_update_holes(full, function)?,
                // A detached replay can authenticate only a complete base.
                None => BTreeMap::new(),
            }),
        };
        Ok(holes.get(&base.id).map(|missing| (declaration, missing)))
    }
}
