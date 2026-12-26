//! Independent internal record composition; Vec element profiles stay frozen.
#[cfg(test)]
use super::{copy_record_collection, owned_leaf_collection};
use super::{DeclarationId, DeclarationIndex, DeclarationKind, IdentityOrigin, ResolvedType};
use std::collections::BTreeSet;
#[cfg(test)]
pub(crate) mod saved;

pub(crate) fn vector(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::VEC_ID
        && index.declaration(declaration).is_some_and(|d|
            d.kind == DeclarationKind::Record && d.identity_origin == IdentityOrigin::CompilerOwned)
        && matches!(arguments.as_slice(), [element]
            if crate::vec_ops::resolved_vec_element_is_admitted(element)
                || super::copy_record_collection::element(index, element)
                || super::owned_leaf_collection::runtime_element(index, element)))
}

/// Whether a record that owns a vector may own a map or a set beside it. Every
/// engine keeps both as leaves of one record; the walks below ask only here.
pub(crate) const MAPS_BESIDE_VECTORS: bool = true;

/// A field that a record with a vector owns as one leaf. Every admission walk
/// of the profile asks this one predicate: `admitted`, its funded twins in
/// `declared_collection::paid::early`, `loan_plan::paid_predicates` and the
/// record destructure of the cleanup replay. Its source twin is
/// `collection_record::owned_field`.
pub(crate) fn owned_field(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    payload_field(index, ty)
        || crate::cleanup::sealed_outcome_lifecycle(ty).is_some()
        || (MAPS_BESIDE_VECTORS && crate::map_ops::is_collection(ty))
}

/// The leaves of a record in a case of a nested outcome.
pub(crate) fn payload_field(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::String | ResolvedType::Bytes) || vector(index, ty)
}

/// [`admitted`] for the frozen Project selectors, whose private calls carry no
/// record that owns a map beside its vector.
pub(crate) fn selector_admitted(root: &ResolvedType, index: &DeclarationIndex) -> bool {
    !vector_instance(index, root) && admitted(root, index) && !holds_map(root, index)
}

/// Only for an admitted record, whose tree is finite and bounded.
fn holds_map(root: &ResolvedType, index: &DeclarationIndex) -> bool {
    let mut pending = vec![root];
    while let Some(ty) = pending.pop() {
        if crate::map_ops::is_collection(ty) {
            return true;
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            continue;
        };
        if arguments.is_empty() {
            let fields = index.record_fields(declaration).into_iter().flatten();
            pending.extend(fields.map(|field| &field.ty));
        }
    }
    false
}

/// An exact Vec<T> field. Its T belongs to the record, never a caller.
fn template_vector(owner: &DeclarationId, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::VEC_ID
            && matches!(arguments.as_slice(), [ResolvedType::TypeParameter { owner: actual, index: 0 }] if actual == owner))
}

/// Flat shape only. The funded walkers can authenticate it without constructing
/// any substituted type, collection or temporary identity.
pub(crate) fn vector_template(index: &DeclarationIndex, owner: &DeclarationId) -> bool {
    if !matches!(index.type_parameters(owner), Some([_]))
        || index.declaration(owner).is_none_or(|d| {
            d.kind != DeclarationKind::Record || d.identity_origin != IdentityOrigin::Explicit
        })
        || index.has_record_invariant(owner)
    {
        return false;
    }
    let Some(fields) = index.record_fields(owner) else {
        return false;
    };
    if fields.len() > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
        return false;
    }
    let mut vectors = 0;
    for (position, field) in fields.iter().enumerate() {
        if usize::try_from(field.index) != Ok(position)
            || index.declaration(&field.id).is_none_or(|item| {
                item.kind != DeclarationKind::Field
                    || item.identity_origin != IdentityOrigin::Explicit
                    || item.owner.as_ref() != Some(owner)
                    || item.name != field.name
            })
        {
            return false;
        }
        if template_vector(owner, &field.ty) {
            let ResolvedType::Nominal { declaration, .. } = &field.ty else {
                return false;
            };
            if index.declaration(declaration).is_none_or(|item| {
                item.kind != DeclarationKind::Record
                    || item.identity_origin != IdentityOrigin::CompilerOwned
            }) {
                return false;
            }
            vectors += 1;
        } else if !matches!(field.ty, ResolvedType::I64 | ResolvedType::Bool) {
            return false;
        }
    }
    (1..=crate::cleanup::MAX_CLEANUP_OWNED_LEAVES).contains(&vectors)
}

pub(crate) fn vector_instance(index: &DeclarationIndex, root: &ResolvedType) -> bool {
    matches!(root, ResolvedType::Nominal { declaration, arguments }
        if matches!(arguments.as_slice(), [ResolvedType::I64 | ResolvedType::Bool])
            && vector_template(index, declaration))
}

/// A direct projection has no nested path. The already typed leaf supplies
/// the concrete argument for this owner and field identity.
pub(crate) fn vector_projection(
    index: &DeclarationIndex,
    place: &super::Place,
    leaf: &ResolvedType,
) -> bool {
    let [super::PlaceProjection::Field(field)] = place.projections.as_slice() else {
        return false;
    };
    let Some(owner) = index
        .declaration(field)
        .and_then(|item| item.owner.as_ref())
    else {
        return false;
    };
    matches!(leaf, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::VEC_ID
            && matches!(arguments.as_slice(), [ResolvedType::I64 | ResolvedType::Bool]))
        && vector_template(index, owner)
        && index.record_fields(owner).is_some_and(|fields| {
            fields
                .iter()
                .any(|item| &item.id == field && template_vector(owner, &item.ty))
        })
}

pub(crate) fn admitted(root: &ResolvedType, index: &DeclarationIndex) -> bool {
    if vector_instance(index, root) {
        return true;
    }
    if !matches!(root, ResolvedType::Nominal { declaration, arguments }
        if arguments.is_empty() && index.declaration(declaration).is_some_and(|d| d.kind == DeclarationKind::Record))
    {
        return false;
    }
    enum Frame {
        Enter(ResolvedType, usize),
        Leave(DeclarationId),
    }
    let mut pending = vec![Frame::Enter(root.clone(), 1)];
    let mut active = BTreeSet::new();
    let mut fields = 0usize;
    let mut leaves = 0usize;
    let mut has_vector = false;
    while let Some(frame) = pending.pop() {
        match frame {
            Frame::Enter(ty, _) if owned_field(index, &ty) => {
                has_vector |= vector(index, &ty);
                leaves += 1;
            }
            Frame::Enter(ty, _) if crate::vec_ops::resolved_element_is_admitted(&ty) => {}
            Frame::Enter(ty, _) if super::generic_result::copy_field(index, &ty) => {}
            Frame::Enter(
                ResolvedType::Nominal {
                    declaration,
                    arguments,
                },
                depth,
            ) => {
                if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH
                    || !arguments.is_empty()
                    || index
                        .type_parameters(&declaration)
                        .is_none_or(|p| !p.is_empty())
                    || index.declaration(&declaration).is_none_or(|d| {
                        d.kind != DeclarationKind::Record
                            || d.identity_origin != IdentityOrigin::Explicit
                    })
                    || index.has_record_invariant(&declaration)
                    || !active.insert(declaration.clone())
                {
                    return false;
                }
                let Some(declared) = index.record_fields(&declaration) else {
                    return false;
                };
                let Some(next) = fields.checked_add(declared.len()) else {
                    return false;
                };
                fields = next;
                if fields > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
                    return false;
                }
                for (position, field) in declared.iter().enumerate() {
                    if usize::try_from(field.index) != Ok(position)
                        || index.declaration(&field.id).is_none_or(|d| {
                            d.kind != DeclarationKind::Field
                                || d.identity_origin != IdentityOrigin::Explicit
                                || d.owner.as_ref() != Some(&declaration)
                                || d.name != field.name
                        })
                    {
                        return false;
                    }
                }
                pending.push(Frame::Leave(declaration));
                pending.extend(
                    declared
                        .iter()
                        .rev()
                        .map(|field| Frame::Enter(field.ty.clone(), depth + 1)),
                );
            }
            Frame::Leave(declaration) => {
                active.remove(&declaration);
            }
            Frame::Enter(_, _) => return false,
        }
        if leaves > crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
            return false;
        }
    }
    has_vector
}

/// Negative frozen-profile guard over authenticated module type declarations.
/// This grants no admission; missing or excessive reachable record inventories fail closed.
/// Ordinary declaration replay independently rejects recursive record cycles.
pub(crate) fn function_requires_profile_by<'a>(
    function: &super::ResolvedFunction,
    lookup: impl Fn(&DeclarationId) -> Option<&'a super::ResolvedTypeDeclaration>,
) -> bool {
    fn contains<'a>(
        root: &ResolvedType,
        lookup: &impl Fn(&DeclarationId) -> Option<&'a super::ResolvedTypeDeclaration>,
    ) -> bool {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = root
        else {
            return false;
        };
        if crate::prelude::is_compiler_owned_id(declaration.as_str()) {
            return false;
        }
        let Some(item) = lookup(declaration) else {
            return true;
        };
        if !matches!(item.kind, super::ResolvedTypeDeclarationKind::Record { .. }) {
            return false;
        }
        let mut pending = vec![(declaration.clone(), arguments.clone())];
        let mut visited = BTreeSet::new();
        let mut work = 0usize;
        while let Some((id, arguments)) = pending.pop() {
            if !visited.insert((id.clone(), arguments.clone())) {
                continue;
            }
            let Some(item) = lookup(&id) else { return true };
            let super::ResolvedTypeDeclarationKind::Record { fields } = &item.kind else {
                continue;
            };
            work = match work.checked_add(fields.len()) {
                Some(n) if n <= crate::cleanup::MAX_CLEANUP_VISITED_FIELDS => n,
                _ => return true,
            };
            for field in fields {
                let Ok(ty) = super::substitute_type(&field.ty, &id, &arguments) else {
                    return true;
                };
                if let ResolvedType::Nominal {
                    declaration,
                    arguments,
                } = ty
                {
                    if declaration.as_str() == crate::prelude::VEC_ID {
                        return true;
                    }
                    if !crate::prelude::is_compiler_owned_id(declaration.as_str()) {
                        pending.push((declaration, arguments));
                    }
                }
            }
        }
        false
    }
    if contains(&function.return_type, &lookup)
        || function.params.iter().any(|p| contains(&p.ty, &lookup))
    {
        return true;
    }
    let mut found = false;
    super::function_value::walk(function, |expr| found |= contains(&expr.ty, &lookup));
    found
}

pub(crate) fn function_requires_profile(
    program: &super::ResolvedProgram,
    function: &super::ResolvedFunction,
) -> bool {
    function_requires_profile_by(function, |id| program.type_declaration(id))
}

pub(crate) fn program_requires_profile(program: &super::ResolvedProgram) -> bool {
    program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|i| &i.function))
        .any(|function| function_requires_profile(program, function))
}

/// Authenticate the full stable field path. The ordinary place validator also
/// binds the first field's record to the expression's lexical root binding.
pub(crate) fn projected_field(
    index: &DeclarationIndex,
    place: &super::Place,
    expected: &ResolvedType,
) -> bool {
    vector_projection(index, place, expected)
        || projected_field_in(index, place, expected, admitted)
}

/// Typed Map and Set fields belong to the internal text-record profile, or
/// stand beside a vector. Keep Vec-only callers on their existing root and leaf
/// restrictions.
pub(crate) fn projected_map_field(
    index: &DeclarationIndex,
    place: &super::Place,
    expected: &ResolvedType,
) -> bool {
    crate::map_ops::is_typed_collection(expected)
        && projected_field_in(
            index,
            place,
            expected,
            super::owned_text_record::runtime_admitted,
        )
}

fn projected_field_in(
    index: &DeclarationIndex,
    place: &super::Place,
    expected: &ResolvedType,
    admits_root: fn(&ResolvedType, &DeclarationIndex) -> bool,
) -> bool {
    let Some(super::PlaceProjection::Field(first)) = place.projections.first() else {
        return false;
    };
    let Some(root) = index
        .declaration(first)
        .and_then(|field| field.owner.as_ref())
    else {
        return false;
    };
    let mut ty = ResolvedType::Nominal {
        declaration: root.clone(),
        arguments: Vec::new(),
    };
    if !admits_root(&ty, index) {
        return false;
    }
    for projection in &place.projections {
        let super::PlaceProjection::Field(id) = projection else {
            return false;
        };
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = &ty
        else {
            return false;
        };
        let Some(field) = index
            .record_fields(declaration)
            .and_then(|fields| fields.iter().find(|f| f.id == *id))
        else {
            return false;
        };
        let Ok(next) = super::substitute_type(&field.ty, declaration, arguments) else {
            return false;
        };
        ty = next;
    }
    ty == *expected
}

pub(crate) fn borrowed_vec_argument(
    program: &dyn crate::cleanup::ReplayContext,
    call: &super::ResolvedExpr,
    position: usize,
    argument: &super::ResolvedExpr,
) -> bool {
    let super::ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        ..
    } = &call.kind
    else {
        return false;
    };
    let (Some(op), [element]) = (
        crate::vec_ops::by_id(callee.as_str()),
        type_arguments.as_slice(),
    ) else {
        return false;
    };
    op.param_ownership_for(position, element) == super::OwnershipMode::Borrow
        && vector(program.declarations(), &argument.ty)
        && matches!(&argument.kind, super::ResolvedExprKind::Place(place)
            if projected_field(program.declarations(), place, &argument.ty))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(in crate::hir) mod identity_before;
