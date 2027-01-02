//! Which definite moves one record update can repair, derived from resolved
//! declarations alone. Source admission is never consulted.
use super::*;

/// The path must select one `Bytes` leaf or one whole owned byte record, and
/// exactly one initializer must replace the direct field that contains it.
/// Each field type is substituted with the arguments of the record it is in.
pub(super) fn covers(
    declarations: &DeclarationIndex,
    root: &ResolvedType,
    fields: &[ResolvedFieldInitializer],
    path: &[PlaceProjection],
) -> bool {
    let Some(PlaceProjection::Field(direct)) = path.first() else {
        return false;
    };
    if fields.iter().filter(|item| item.field == *direct).count() != 1 {
        return false;
    }
    let mut selected = std::borrow::Cow::Borrowed(root);
    for projection in path {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = selected.as_ref()
        else {
            return false;
        };
        let PlaceProjection::Field(id) = projection else {
            return false;
        };
        let Some(field) = declarations
            .record_fields(declaration)
            .and_then(|declared| declared.iter().find(|field| field.id == *id))
        else {
            return false;
        };
        let next = if field.ty.is_substitution_leaf() {
            std::borrow::Cow::Borrowed(&field.ty)
        } else {
            let Ok(ty) = substitute_type(&field.ty, declaration, arguments) else {
                return false;
            };
            std::borrow::Cow::Owned(ty)
        };
        selected = next;
    }
    // The classifier admits a direct `Bytes` leaf as well as a record. The
    // path is not empty, so the root itself is never the selected type.
    crate::hir::type_reachability::is_admitted_nested_owned_byte_record(
        declarations,
        selected.as_ref(),
    )
}

/// Copy already covered paths after charging the outer entry, every set entry
/// and every path buffer. Identity clones share their existing text.
pub(super) fn collect(
    moved: &BTreeMap<Vec<PlaceProjection>, Availability>,
) -> Result<BTreeSet<Vec<DeclarationId>>, Diagnostic> {
    scope_checkpoint::charge::reserve(backing(moved))?;
    let mut holes = BTreeSet::new();
    for path in moved.keys() {
        let mut ids = Vec::with_capacity(path.len());
        for projection in path {
            let PlaceProjection::Field(id) = projection else {
                return Err(hir_error_static(
                    "record update hole is not a record field path",
                ));
            };
            ids.push(id.clone());
        }
        holes.insert(ids);
    }
    Ok(holes)
}

fn backing(moved: &BTreeMap<Vec<PlaceProjection>, Availability>) -> Option<usize> {
    use crate::cleanup_plan::replay_btree_node_upper;
    let entry = replay_btree_node_upper::<Vec<DeclarationId>, ()>()?;
    let mut bytes = replay_btree_node_upper::<ExpressionId, BTreeSet<Vec<DeclarationId>>>()?
        .checked_add(entry.checked_mul(moved.len())?)?;
    for path in moved.keys() {
        let ids = path
            .len()
            .checked_mul(std::mem::size_of::<DeclarationId>())?;
        bytes = bytes.checked_add(ids)?;
    }
    Some(bytes)
}
