//! Authenticated nonescaping views of existing record String leaves.
use super::{
    Declaration, DeclarationId, DeclarationIndex, DeclarationKind, IdentityOrigin, PlaceProjection,
    ResolvedType,
};

/// A declaration of the source: with a written identity, or with the automatic
/// one that the parser gives it. A view needs no identity that survives a
/// rename. An origin that contradicts its identity is a forgery.
pub(super) fn authored(declaration: &Declaration) -> bool {
    match declaration.identity_origin {
        IdentityOrigin::Explicit => true,
        IdentityOrigin::Automatic => declaration.id.as_str().starts_with("auto:"),
        IdentityOrigin::CompilerOwned => false,
    }
}

/// Every declaration that a stored type is made of has the origin that its
/// identity says, whatever holds the type: a payload, a box, a map or a vector.
pub(super) fn validate_origins(
    index: &DeclarationIndex,
) -> Result<(), crate::diagnostic::Diagnostic> {
    for declaration in index.declarations() {
        if !matches!(
            declaration.kind,
            DeclarationKind::Resource
                | DeclarationKind::Record
                | DeclarationKind::Class
                | DeclarationKind::Variant
                | DeclarationKind::VariantCase
                | DeclarationKind::Field
                | DeclarationKind::CaseField
        ) {
            continue;
        }
        let compiler = crate::prelude::is_compiler_owned_id(declaration.id.as_str());
        let consistent = match declaration.identity_origin {
            IdentityOrigin::CompilerOwned => compiler,
            _ => !compiler && authored(declaration),
        };
        if !consistent {
            return Err(super::hir_error(format!(
                "declaration `{}` has an origin that contradicts its identity",
                declaration.id
            )));
        }
    }
    Ok(())
}

/// The root's ownership and availability belong to the caller's live scope.
/// This proof authenticates every nominal and field against ordinary declarations;
/// a path or cached result type alone never grants access to a String carrier.
pub(crate) fn admitted(
    index: &DeclarationIndex,
    root: &ResolvedType,
    path: &[PlaceProjection],
) -> bool {
    if path.is_empty()
        || path.len() > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH
        || !super::owned_text_record::runtime_admitted(root, index)
    {
        return false;
    }
    let mut ty = root;
    for (position, projection) in path.iter().enumerate() {
        let PlaceProjection::Field(id) = projection else {
            return false;
        };
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            return false;
        };
        if !arguments.is_empty()
            || index
                .type_parameters(declaration)
                .is_none_or(|p| !p.is_empty())
            || index
                .declaration(declaration)
                .is_none_or(|d| d.kind != DeclarationKind::Record || !authored(d))
            || index.has_unchecked_record_invariant(declaration, position + 1)
        {
            return false;
        }
        let Some(fields) = index.record_fields(declaration) else {
            return false;
        };
        let Some((position, field)) = fields.iter().enumerate().find(|(_, f)| &f.id == id) else {
            return false;
        };
        if usize::try_from(field.index) != Ok(position)
            || index.declaration(id).is_none_or(|d| {
                d.kind != DeclarationKind::Field
                    || !authored(d)
                    || d.owner.as_ref() != Some(declaration)
                    || d.name != field.name
            })
        {
            return false;
        }
        ty = &field.ty;
    }
    *ty == ResolvedType::String
}

/// Loop shape checks have no local scope. Ordinary expression replay separately
/// binds the actual root and replays this same full path against that root.
pub(crate) fn path_admitted(index: &DeclarationIndex, path: &[PlaceProjection]) -> bool {
    let Some(PlaceProjection::Field(first)) = path.first() else {
        return false;
    };
    let Some(owner) = index.declaration(first).and_then(|d| d.owner.as_ref()) else {
        return false;
    };
    admitted(
        index,
        &ResolvedType::Nominal {
            declaration: owner.clone(),
            arguments: vec![],
        },
        path,
    )
}

#[cfg(test)]
mod tests;
