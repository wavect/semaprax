//! Runtime-only support for the verifier-authenticated acyclic nested record profile.

mod copy_record_match;
#[cfg(test)]
mod sealed_outcome_tests;
pub(super) use copy_record_match::{
    admitted as copy_record_scalar_match, bind as bind_copy_record_pattern,
};

use std::collections::BTreeSet;
use std::sync::Arc;

use super::{Environment, Evaluator, Flow, OwnedRecordValue, OwnedVariantValue, Value};
use crate::hir::{self, ResolvedType, ValueId};

/// An owning `Option` or `Result` in a record field, moved and dropped as one value.
fn is_sealed(ty: &ResolvedType) -> bool {
    crate::cleanup::sealed_outcome_lifecycle(ty).is_some()
}

pub(super) fn is_admitted_owned_byte_record(
    declarations: &hir::DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    matches!(ty, ResolvedType::Nominal { .. })
        && classify_record(declarations, ty).is_some_and(|profile| profile.has_bytes)
}

/// One bounded acyclic record or class carrier the evaluator can build.
///
/// This is the same classifier that authenticates a projected field read
/// ([`admitted_owned_record_field`]), so a route that can read `p.x` can also
/// build the `p` it reads from. A Copy-only carrier adds no cleanup leaf: the
/// classifier admits only scalars, `Bytes`, and further bounded record or
/// class carriers, so the extra shapes over the owned-byte profile are exactly
/// the trees that own nothing.
pub(super) fn record_construction_is_admitted(
    declarations: &hir::DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    classify_record(declarations, ty).is_some()
}

pub(super) fn record_update_is_admitted(
    declarations: &hir::DeclarationIndex,
    result: &ResolvedType,
    record: &hir::DeclarationId,
    fields: &[hir::ResolvedFieldInitializer],
) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = result
    else {
        return false;
    };
    if declaration != record || hir::owned_collection_record::admitted(result, declarations) {
        return false;
    }
    let Some(profile) = classify_record(declarations, result) else {
        return false;
    };
    let Some(declared) = declarations.record_fields(record) else {
        return false;
    };
    // A bounded Copy tree can reuse every untouched field. Only a carrier
    // with an owned leaf needs the narrower transfer profile below. Its
    // nested child may itself be Copy when the parent owns a direct Bytes.
    if profile.has_bytes
        && !hir::is_flat_owned_byte_record(declarations, result)
        && !hir::owned_text_record::admitted(result, declarations)
        && !profile.has_variant
        && !declared.iter().any(|field| {
            hir::substitute_type(&field.ty, record, arguments).is_ok_and(|ty| {
                matches!(&ty, ResolvedType::Nominal { .. })
                    && classify_record(declarations, &ty).is_some()
            })
        })
    {
        return false;
    }
    let mut seen = BTreeSet::new();
    fields.iter().all(|replacement| {
        seen.insert(replacement.field.clone())
            && declared.iter().any(|field| {
                field.id == replacement.field
                    && hir::substitute_type(&field.ty, record, arguments)
                        .is_ok_and(|ty| ty == replacement.value.ty)
            })
    })
}

pub(super) fn update_owned_record(
    declarations: &hir::DeclarationIndex,
    expected: &ResolvedType,
    record: Arc<OwnedRecordValue>,
    replacements: Vec<(hir::DeclarationId, Value)>,
) -> Result<Value, Flow> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = expected
    else {
        return Err(Flow::Guard("record update result is not nominal"));
    };
    let declared = declarations
        .record_fields(declaration)
        .ok_or(Flow::Guard("record update has no field inventory"))?;
    let mut seen = BTreeSet::new();
    for (field, value) in &replacements {
        if !seen.insert(field) {
            return Err(Flow::Guard("record update repeats a replacement field"));
        }
        let ty = declared
            .iter()
            .find(|candidate| candidate.id == *field)
            .and_then(|candidate| hir::substitute_type(&candidate.ty, declaration, arguments).ok())
            .ok_or(Flow::Guard("record update replaces an unknown field"))?;
        validate_runtime_value(declarations, &ty, value, true)?;
    }
    let has_bytes = validate_runtime_record(declarations, expected, &record, true, Some(&seen))?;
    drop(seen);
    let mut record = if !has_bytes {
        OwnedRecordValue {
            record: record.record.clone(),
            fields: record
                .fields
                .iter()
                .map(|(id, value)| Ok((id.clone(), borrow_alias(value)?)))
                .collect::<Result<_, Flow>>()?,
        }
    } else {
        Arc::try_unwrap(record)
            .map_err(|_| Flow::Guard("record update base still has a live alias"))?
    };
    for (field, value) in replacements {
        let old = record
            .fields
            .insert(field, value)
            .ok_or(Flow::Guard("record update replacement field is absent"))?;
        drop(old);
    }
    Ok(Value::Record(Arc::new(record)))
}

/// Returns whether the root record owns anything.
fn validate_runtime_record(
    declarations: &hir::DeclarationIndex,
    expected: &ResolvedType,
    root: &Arc<OwnedRecordValue>,
    require_unique: bool,
    replacements: Option<&BTreeSet<&hir::DeclarationId>>,
) -> Result<bool, Flow> {
    let repairable =
        replacements.is_some() && hir::is_repairable_byte_record(declarations, expected);
    let mut pending = vec![(expected.clone(), root, 1usize, false)];
    let mut visited = 0usize;
    let mut root_owns = None;
    while let Some((ty, record, depth, covered)) = pending.pop() {
        let owns_bytes = classify_record(declarations, &ty)
            .ok_or(Flow::Guard(
                "record update carrier is outside its bounded profile",
            ))?
            .has_bytes;
        root_owns.get_or_insert(owns_bytes);
        if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH
            || (require_unique && owns_bytes && Arc::strong_count(record) != 1)
        {
            return Err(Flow::Guard(
                "record update carrier is aliased or over-depth",
            ));
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            return Err(Flow::Guard("record update carrier has a non-record type"));
        };
        let declared = declarations
            .record_fields(&declaration)
            .ok_or(Flow::Guard("record update carrier type is not a record"))?;
        if record.record != declaration || record.fields.len() != declared.len() {
            return Err(Flow::Guard("record update carrier shape is inconsistent"));
        }
        visited = visited
            .checked_add(declared.len())
            .ok_or(Flow::Guard("record update field work overflowed"))?;
        if visited > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
            return Err(Flow::Guard("record update exceeds its field-work bound"));
        }
        for field in declared {
            let field_ty = hir::substitute_type(&field.ty, &declaration, &arguments)
                .map_err(|_| Flow::Guard("record update field substitution failed"))?;
            let value = record
                .fields
                .get(&field.id)
                .ok_or(Flow::Guard("record update carrier omits a field"))?;
            // Coverage starts only at a direct replacement. Continue checking
            // every live sibling, even inside a subtree about to be displaced.
            let replaced = covered
                || (depth == 1
                    && repairable
                    && replacements.is_some_and(|fields| fields.contains(&field.id)));
            if matches!(value, Value::Moved)
                && replaced
                && hir::is_admitted_nested_owned_byte_record(declarations, &field_ty)
            {
                continue;
            }
            if let (ResolvedType::Nominal { .. }, Value::Record(nested)) = (&field_ty, value) {
                pending.push((field_ty, nested, depth + 1, replaced));
            } else {
                validate_runtime_value(declarations, &field_ty, value, require_unique)?;
            }
        }
    }
    Ok(root_owns.unwrap_or(false))
}

fn validate_runtime_value(
    declarations: &hir::DeclarationIndex,
    expected: &ResolvedType,
    value: &Value,
    require_unique: bool,
) -> Result<(), Flow> {
    match (expected, value) {
        (ResolvedType::I64, Value::Int(_))
        | (ResolvedType::I32, Value::Int32(_))
        | (ResolvedType::U8, Value::Uint8(_))
        | (ResolvedType::Usize, Value::Usize(_))
        | (ResolvedType::Char, Value::Char(_))
        | (ResolvedType::F32, Value::Float32(_))
        | (ResolvedType::F64, Value::Float64(_))
        | (ResolvedType::Bool, Value::Bool(_))
        | (ResolvedType::Bytes, Value::Bytes(_))
        | (ResolvedType::String, Value::String(_)) => Ok(()),
        (ResolvedType::StringMap, Value::Map(map))
            if !require_unique || Arc::strong_count(map) == 1 =>
        {
            Ok(())
        }
        (expected, Value::Collection(map))
            if crate::map_ops::is_collection(expected)
                && &map.ty == expected
                && (!require_unique || Arc::strong_count(map) == 1) =>
        {
            Ok(())
        }
        (ResolvedType::Nominal { arguments, .. }, Value::Vec(vector))
            if hir::owned_collection_record::vector(declarations, expected)
                && arguments.first() == Some(&vector.element)
                && vector.generation != 0
                && vector.values.len() <= vector.capacity
                && vector.capacity
                    <= hir::owned_leaf_collection::capacity(declarations, &vector.element)
                        as usize
                && (!require_unique || Arc::strong_count(vector) == 1)
                && super::owned_vec::elements_match_type(
                    declarations,
                    &vector.values,
                    &vector.element,
                ) =>
        {
            Ok(())
        }
        (ResolvedType::Nominal { .. }, Value::Variant(carrier))
            if super::is_admitted_fieldless_variant(declarations, expected)
                && &carrier.ty == expected
                && carrier.fields.is_empty()
                && declarations
                    .variant_cases(&carrier.variant)
                    .is_some_and(|cases| {
                        cases
                            .iter()
                            .any(|case| case.id == carrier.case && case.fields.is_empty())
                    }) =>
        {
            Ok(())
        }
        (ResolvedType::Nominal { arguments, .. }, Value::Variant(carrier))
            if (hir::generic_result::copy_carrier(declarations, expected)
                || is_sealed(expected))
                && &carrier.ty == expected
                && expected.nominal_id() == Some(&carrier.variant) =>
        {
            let case = declarations
                .variant_cases(&carrier.variant)
                .and_then(|cases| cases.iter().find(|case| case.id == carrier.case))
                .filter(|case| case.fields.len() == carrier.fields.len())
                .ok_or(Flow::Guard("record member has an unknown variant case"))?;
            for field in &case.fields {
                let ty = hir::substitute_type(&field.ty, &carrier.variant, arguments)
                    .map_err(|_| Flow::Guard("record member payload has no concrete type"))?;
                let value = carrier
                    .fields
                    .get(&field.id)
                    .ok_or(Flow::Guard("record member lacks its variant payload"))?;
                validate_runtime_value(declarations, &ty, value, require_unique)?;
            }
            Ok(())
        }
        (ResolvedType::Nominal { .. }, Value::Record(record)) => {
            validate_runtime_record(declarations, expected, record, require_unique, None).map(drop)
        }
        _ => Err(Flow::Guard(
            "record update value has the wrong runtime type",
        )),
    }
}

/// Authenticate every stable field identity in a projected place. The first
/// field identifies the root nominal; every subsequent field must belong to
/// the exact nominal selected by its predecessor.
pub(super) fn admitted_owned_record_field(
    declarations: &hir::DeclarationIndex,
    root: &ResolvedType,
    place: &hir::Place,
    leaf: &ResolvedType,
) -> bool {
    let admitted_root = classify_record(declarations, root).is_some();
    if place.projections.is_empty() || !admitted_root {
        return false;
    }
    let mut ty = root.clone();
    for projection in &place.projections {
        let hir::PlaceProjection::Field(field) = projection else {
            return false;
        };
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = &ty
        else {
            return false;
        };
        let Some(next) = declarations
            .record_fields(declaration)
            .and_then(|fields| fields.iter().find(|candidate| candidate.id == *field))
            .and_then(|field| hir::substitute_type(&field.ty, declaration, arguments).ok())
        else {
            return false;
        };
        ty = next;
    }
    ty == *leaf
}

pub(super) fn record_pattern_is_admitted(
    declarations: &hir::DeclarationIndex,
    mode: hir::ResolvedMatchMode,
    ty: &ResolvedType,
    pattern: &hir::ResolvedMatchPattern,
) -> bool {
    if !classify_record(declarations, ty).is_some_and(|profile| profile.has_bytes) {
        return false;
    }
    pattern_is_exact(declarations, mode, ty, pattern, &mut BTreeSet::new())
}

pub(super) fn take_owned_place(environment: &mut Environment, place: &hir::Place) -> Option<Value> {
    let value = environment
        .iter_mut()
        .rev()
        .find(|(key, _)| key == &place.root)
        .map(|(_, value)| value)?;
    take_at(value, &place.projections)
}

pub(super) fn bind_owned_pattern(
    declarations: &hir::DeclarationIndex,
    root_type: &ResolvedType,
    record: Arc<OwnedRecordValue>,
    fields: &[hir::ResolvedRecordMatchPatternField],
    bindings: &mut Vec<(ValueId, Value)>,
) -> Result<(), Flow> {
    validate_runtime_pattern(declarations, root_type, &record, fields, true)?;
    enum Action<'a> {
        Record(
            Arc<OwnedRecordValue>,
            ResolvedType,
            &'a [hir::ResolvedRecordMatchPatternField],
        ),
        Bind(ValueId, Value),
    }
    let mut pending = vec![Action::Record(record, root_type.clone(), fields)];
    while let Some(action) = pending.pop() {
        let (record, ty, fields) = match action {
            Action::Record(record, ty, fields) => (record, ty, fields),
            Action::Bind(id, value) => {
                bindings.push((id, value));
                continue;
            }
        };
        let owns_bytes = classify_record(declarations, &ty)
            .ok_or(Flow::Guard(
                "owned record pattern is outside its bounded profile",
            ))?
            .has_bytes;
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = &ty
        else {
            return Err(Flow::Guard("owned record pattern has a non-record type"));
        };
        let declared = declarations
            .record_fields(declaration)
            .ok_or(Flow::Guard("owned record pattern type has no fields"))?;
        if owns_bytes {
            let mut record = Arc::try_unwrap(record)
                .map_err(|_| Flow::Guard("owned-byte record still has a live alias at transfer"))?;
            for field in fields.iter().rev() {
                let field_ty = declared
                    .iter()
                    .find(|candidate| candidate.id == field.field)
                    .and_then(|candidate| {
                        hir::substitute_type(&candidate.ty, declaration, arguments).ok()
                    })
                    .ok_or(Flow::Guard("owned record pattern field is not declared"))?;
                let value = record.fields.remove(&field.field).ok_or(Flow::Guard(
                    "owned-byte record pattern references an absent field",
                ))?;
                match &field.pattern {
                    hir::ResolvedRecordMatchFieldPattern::Binding(binding) => {
                        pending.push(Action::Bind(binding.id.clone(), value));
                    }
                    hir::ResolvedRecordMatchFieldPattern::Wildcard => drop(value),
                    hir::ResolvedRecordMatchFieldPattern::Record { fields, .. } => {
                        let Value::Record(nested) = value else {
                            return Err(Flow::Guard(
                                "nested owned pattern reached a non-record carrier",
                            ));
                        };
                        pending.push(Action::Record(nested, field_ty, fields));
                    }
                }
            }
            if !record.fields.is_empty() {
                return Err(Flow::Guard(
                    "owned-byte record transfer left unauthenticated fields",
                ));
            }
        } else {
            for field in fields.iter().rev() {
                let field_ty = declared
                    .iter()
                    .find(|candidate| candidate.id == field.field)
                    .and_then(|candidate| {
                        hir::substitute_type(&candidate.ty, declaration, arguments).ok()
                    })
                    .ok_or(Flow::Guard("Copy record pattern field is not declared"))?;
                let value = record.fields.get(&field.field).ok_or(Flow::Guard(
                    "Copy record pattern references an absent field",
                ))?;
                match &field.pattern {
                    hir::ResolvedRecordMatchFieldPattern::Binding(binding) => {
                        pending.push(Action::Bind(binding.id.clone(), borrow_alias(value)?));
                    }
                    hir::ResolvedRecordMatchFieldPattern::Wildcard => {}
                    hir::ResolvedRecordMatchFieldPattern::Record { fields, .. } => {
                        let Value::Record(nested) = value else {
                            return Err(Flow::Guard(
                                "nested Copy pattern reached a non-record carrier",
                            ));
                        };
                        pending.push(Action::Record(Arc::clone(nested), field_ty, fields));
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn bind_borrowed_pattern(
    declarations: &hir::DeclarationIndex,
    root_type: &ResolvedType,
    record: &Arc<OwnedRecordValue>,
    fields: &[hir::ResolvedRecordMatchPatternField],
    bindings: &mut Vec<(ValueId, Value)>,
) -> Result<(), Flow> {
    validate_runtime_pattern(declarations, root_type, record, fields, false)?;
    enum Action<'a> {
        Record(
            &'a Arc<OwnedRecordValue>,
            &'a [hir::ResolvedRecordMatchPatternField],
        ),
        Bind(ValueId, Value),
    }
    let mut pending = vec![Action::Record(record, fields)];
    while let Some(action) = pending.pop() {
        let (record, fields) = match action {
            Action::Record(record, fields) => (record, fields),
            Action::Bind(id, value) => {
                bindings.push((id, value));
                continue;
            }
        };
        for field in fields.iter().rev() {
            let value = record.fields.get(&field.field).ok_or(Flow::Guard(
                "borrowed record pattern references an absent field",
            ))?;
            match &field.pattern {
                hir::ResolvedRecordMatchFieldPattern::Binding(binding) => {
                    pending.push(Action::Bind(binding.id.clone(), borrow_alias(value)?));
                }
                hir::ResolvedRecordMatchFieldPattern::Wildcard => {}
                hir::ResolvedRecordMatchFieldPattern::Record { fields, .. } => {
                    let Value::Record(nested) = value else {
                        return Err(Flow::Guard(
                            "nested borrowed pattern reached a non-record carrier",
                        ));
                    };
                    pending.push(Action::Record(nested, fields));
                }
            }
        }
    }
    Ok(())
}

fn validate_runtime_pattern(
    declarations: &hir::DeclarationIndex,
    root_type: &ResolvedType,
    root: &Arc<OwnedRecordValue>,
    fields: &[hir::ResolvedRecordMatchPatternField],
    require_unique: bool,
) -> Result<(), Flow> {
    let mut pending = vec![(root_type.clone(), root, fields, 1usize)];
    let mut visited_fields = 0usize;
    while let Some((ty, record, fields, depth)) = pending.pop() {
        let owns_bytes = classify_record(declarations, &ty)
            .ok_or(Flow::Guard("record pattern is outside its bounded profile"))?
            .has_bytes;
        if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH
            || (require_unique && owns_bytes && Arc::strong_count(record) != 1)
            || fields.len() != record.fields.len()
        {
            return Err(Flow::Guard(
                "record pattern disagrees with its bounded runtime carrier",
            ));
        }
        visited_fields = visited_fields
            .checked_add(fields.len())
            .ok_or(Flow::Guard("record pattern field count overflowed"))?;
        if visited_fields > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
            return Err(Flow::Guard("record pattern exceeds its field limit"));
        }
        let mut seen = BTreeSet::new();
        for field in fields {
            if !seen.insert(field.field.clone()) {
                return Err(Flow::Guard("record pattern repeats a runtime field"));
            }
            let value = record.fields.get(&field.field).ok_or(Flow::Guard(
                "record pattern references an absent runtime field",
            ))?;
            match &field.pattern {
                hir::ResolvedRecordMatchFieldPattern::Binding(_) => {}
                hir::ResolvedRecordMatchFieldPattern::Wildcard
                    if !require_unique || !value_needs_drop(value) => {}
                hir::ResolvedRecordMatchFieldPattern::Wildcard => {
                    return Err(Flow::Guard("owned byte subtree reached a wildcard discard"));
                }
                hir::ResolvedRecordMatchFieldPattern::Record {
                    record: expected,
                    instance,
                    fields,
                    ..
                } => {
                    let Value::Record(nested) = value else {
                        return Err(Flow::Guard(
                            "nested pattern reached a non-record runtime carrier",
                        ));
                    };
                    if &nested.record != expected {
                        return Err(Flow::Guard(
                            "nested pattern record identity disagrees with its runtime carrier",
                        ));
                    }
                    pending.push((instance.clone(), nested, fields, depth + 1));
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct RecordProfile {
    has_bytes: bool,
    has_variant: bool,
}

/// A record or class without type arguments whose every field is a scalar: the
/// walk of [`classify_record`] visits each field once and finds nothing owned.
fn flat_scalar_record(declarations: &hir::DeclarationIndex, ty: &ResolvedType) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    arguments.is_empty()
        && declarations
            .record_fields(declaration)
            .is_some_and(|fields| {
                fields.len() <= crate::cleanup::MAX_CLEANUP_VISITED_FIELDS
                    && fields
                        .iter()
                        .all(|field| super::is_admitted_resolved_scalar(&field.ty))
            })
        && declarations
            .type_parameters(declaration)
            .is_some_and(<[_]>::is_empty)
        && declarations.declaration(declaration).is_some_and(|item| {
            matches!(
                item.kind,
                hir::DeclarationKind::Record | hir::DeclarationKind::Class
            )
        })
}

fn classify_record(
    declarations: &hir::DeclarationIndex,
    root: &ResolvedType,
) -> Option<RecordProfile> {
    if flat_scalar_record(declarations, root) {
        return Some(RecordProfile {
            has_bytes: false,
            has_variant: false,
        });
    }
    enum Frame {
        Enter(ResolvedType, usize),
        Leave(String),
    }
    let mut pending = vec![Frame::Enter(root.clone(), 1)];
    let mut active = BTreeSet::new();
    let mut visited_fields = 0usize;
    let mut owned_leaves = 0usize;
    let mut profile = RecordProfile {
        has_bytes: false,
        has_variant: false,
    };
    while let Some(frame) = pending.pop() {
        match frame {
            Frame::Enter(ty, _)
                if matches!(ty, ResolvedType::Bytes | ResolvedType::String)
                    || is_sealed(&ty)
                    || crate::map_ops::is_collection(&ty) =>
            {
                profile.has_bytes = true;
                owned_leaves = owned_leaves.checked_add(1)?;
                if owned_leaves > crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
                    return None;
                }
            }
            Frame::Enter(ty, _) if hir::owned_collection_record::vector(declarations, &ty) => {
                if !hir::owned_collection_record::admitted(root, declarations) {
                    return None;
                }
                profile.has_bytes = true;
                owned_leaves = owned_leaves.checked_add(1)?;
                if owned_leaves > crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
                    return None;
                }
            }
            Frame::Enter(ty, _) if super::is_admitted_resolved_scalar(&ty) => {}
            Frame::Enter(ty, _)
                if super::is_admitted_fieldless_variant(declarations, &ty)
                    || hir::generic_result::copy_carrier(declarations, &ty) =>
            {
                profile.has_variant = true;
            }
            Frame::Enter(ty @ ResolvedType::Nominal { .. }, depth) => {
                if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH {
                    return None;
                }
                let ResolvedType::Nominal {
                    declaration,
                    arguments,
                } = &ty
                else {
                    unreachable!()
                };
                if declarations
                    .type_parameters(declaration)
                    .is_none_or(|parameters| parameters.len() != arguments.len())
                    || !matches!(
                        declarations.declaration(declaration)?.kind,
                        hir::DeclarationKind::Record | hir::DeclarationKind::Class
                    )
                {
                    return None;
                }
                let identity = ty.identity_key();
                if !active.insert(identity.clone()) {
                    return None;
                }
                let fields = declarations.record_fields(declaration)?;
                visited_fields = visited_fields.checked_add(fields.len())?;
                if visited_fields > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
                    return None;
                }
                pending.push(Frame::Leave(identity));
                for field in fields.iter().rev() {
                    pending.push(Frame::Enter(
                        hir::substitute_type(&field.ty, declaration, arguments).ok()?,
                        depth + 1,
                    ));
                }
            }
            Frame::Enter(_, _) => return None,
            Frame::Leave(identity) => {
                active.remove(&identity);
            }
        }
    }
    Some(profile)
}

fn pattern_is_exact(
    declarations: &hir::DeclarationIndex,
    mode: hir::ResolvedMatchMode,
    ty: &ResolvedType,
    pattern: &hir::ResolvedMatchPattern,
    _active: &mut BTreeSet<hir::DeclarationId>,
) -> bool {
    let expected_root = ty;
    enum Frame<'a> {
        Enter {
            ty: ResolvedType,
            record: &'a hir::DeclarationId,
            instance: &'a ResolvedType,
            fields: &'a [hir::ResolvedRecordMatchPatternField],
            depth: usize,
        },
        Leave(String),
    }
    let hir::ResolvedMatchPattern::Record {
        record,
        instance,
        fields,
    } = pattern
    else {
        return false;
    };
    let mut pending = vec![Frame::Enter {
        ty: ty.clone(),
        record,
        instance,
        fields,
        depth: 1,
    }];
    let mut active = BTreeSet::new();
    let mut visited_fields = 0usize;
    while let Some(frame) = pending.pop() {
        let (ty, record, instance, fields, depth) = match frame {
            Frame::Enter {
                ty,
                record,
                instance,
                fields,
                depth,
            } => (ty, record, instance, fields, depth),
            Frame::Leave(identity) => {
                active.remove(&identity);
                continue;
            }
        };
        if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH || instance != &ty {
            return false;
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = &ty
        else {
            return false;
        };
        let Some(declared_fields) = declarations.record_fields(declaration) else {
            return false;
        };
        if declarations
            .type_parameters(declaration)
            .is_none_or(|parameters| parameters.len() != arguments.len())
            || declarations
                .declaration(declaration)
                .is_none_or(|item| item.kind != hir::DeclarationKind::Record)
            || record != declaration
            || fields.len() != declared_fields.len()
            || !active.insert(ty.identity_key())
        {
            return false;
        }
        visited_fields = match visited_fields.checked_add(fields.len()) {
            Some(total) if total <= crate::cleanup::MAX_CLEANUP_VISITED_FIELDS => total,
            _ => return false,
        };
        pending.push(Frame::Leave(ty.identity_key()));
        let mut seen = BTreeSet::new();
        for field in fields.iter().rev() {
            let Some(declared) = declared_fields
                .iter()
                .find(|candidate| candidate.id == field.field)
            else {
                return false;
            };
            if !seen.insert(field.field.clone()) {
                return false;
            }
            let Ok(declared_ty) = hir::substitute_type(&declared.ty, declaration, arguments) else {
                return false;
            };
            let sealed = is_sealed(&declared_ty);
            let owns = sealed
                || (matches!(declared_ty, ResolvedType::Bytes | ResolvedType::String)
                    || crate::map_ops::is_collection(&declared_ty)
                    || hir::owned_collection_record::vector(declarations, &declared_ty))
                || classify_record(declarations, &declared_ty)
                    .is_some_and(|profile| profile.has_bytes);
            match &field.pattern {
                hir::ResolvedRecordMatchFieldPattern::Binding(binding) => {
                    let subtree = mode == hir::ResolvedMatchMode::Own
                        && hir::owned_record_subtree::admitted(
                            declarations,
                            expected_root,
                            &declared_ty,
                        );
                    // An outcome leaves its field by a move only.
                    if sealed && mode != hir::ResolvedMatchMode::Own {
                        return false;
                    }
                    if owns
                        && !sealed
                        && !subtree
                        && !(matches!(declared_ty, ResolvedType::Bytes | ResolvedType::String)
                            || crate::map_ops::is_collection(&declared_ty)
                            || hir::owned_collection_record::vector(declarations, &declared_ty))
                    {
                        return false;
                    }
                    let ownership = if owns {
                        match mode {
                            hir::ResolvedMatchMode::Own => hir::OwnershipMode::Own,
                            hir::ResolvedMatchMode::Borrow => hir::OwnershipMode::Borrow,
                            hir::ResolvedMatchMode::Value => return false,
                        }
                    } else {
                        hir::OwnershipMode::Value
                    };
                    if binding.ty != declared_ty || binding.ownership != ownership {
                        return false;
                    }
                }
                hir::ResolvedRecordMatchFieldPattern::Wildcard => {
                    if mode != hir::ResolvedMatchMode::Borrow && owns {
                        return false;
                    }
                }
                hir::ResolvedRecordMatchFieldPattern::Record {
                    record,
                    instance,
                    fields,
                } => {
                    if (matches!(declared_ty, ResolvedType::Bytes | ResolvedType::String)
                        || crate::map_ops::is_collection(&declared_ty)
                        || hir::owned_collection_record::vector(declarations, &declared_ty))
                        || classify_record(declarations, &declared_ty).is_none()
                    {
                        return false;
                    }
                    pending.push(Frame::Enter {
                        ty: declared_ty,
                        record,
                        instance,
                        fields,
                        depth: depth + 1,
                    });
                }
            }
        }
    }
    true
}

fn take_at(value: &mut Value, projections: &[hir::PlaceProjection]) -> Option<Value> {
    let mut current = value;
    for projection in projections {
        let hir::PlaceProjection::Field(field) = projection else {
            return None;
        };
        let Value::Record(record) = current else {
            return None;
        };
        current = Arc::get_mut(record)?.fields.get_mut(field)?;
    }
    (!matches!(current, Value::Moved)).then(|| std::mem::replace(current, Value::Moved))
}

fn value_needs_drop(value: &Value) -> bool {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Bytes(_)
            | Value::String(_)
            | Value::Map(_)
            | Value::Collection(_)
            | Value::Vec(_) => return true,
            Value::Record(record) => pending.extend(record.fields.values()),
            Value::Variant(variant) => pending.extend(variant.fields.values()),
            _ => {}
        }
    }
    false
}

/// Whether this is a Copy scalar, or a record or variant of such values.
fn is_plain(value: &Value) -> bool {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Int(_)
            | Value::Uint32(_)
            | Value::Int32(_)
            | Value::Uint8(_)
            | Value::Usize(_)
            | Value::Char(_)
            | Value::Float32(_)
            | Value::Float64(_)
            | Value::Bool(_) => {}
            Value::Record(record) => pending.extend(record.fields.values()),
            Value::Variant(variant) => pending.extend(variant.fields.values()),
            _ => return false,
        }
    }
    true
}

fn borrow_alias(value: &Value) -> Result<Value, Flow> {
    Ok(match value {
        Value::Int(value) => Value::Int(*value),
        Value::Uint32(value) => Value::Uint32(*value),
        Value::Int32(value) => Value::Int32(*value),
        Value::Uint8(value) => Value::Uint8(*value),
        Value::Usize(value) => Value::Usize(*value),
        Value::Char(value) => Value::Char(*value),
        Value::Float32(value) => Value::Float32(*value),
        Value::Float64(value) => Value::Float64(*value),
        Value::Bool(value) => Value::Bool(*value),
        Value::Bytes(value) => Value::Bytes(value.borrow_alias()?),
        Value::String(value) => Value::String(value.clone()),
        Value::Map(value) => Value::Map(Arc::clone(value)),
        Value::Collection(value) => Value::Collection(Arc::clone(value)),
        Value::Vec(value) => Value::Vec(Arc::clone(value)),
        Value::Record(value) => Value::Record(Arc::clone(value)),
        // A Copy carrier owns nothing, so its aliases may share it.
        Value::Variant(carrier) if carrier.fields.values().all(is_plain) => {
            Value::Variant(Arc::clone(carrier))
        }
        _ => {
            return Err(Flow::Guard(
                "borrowed nested record contains a closed value kind",
            ));
        }
    })
}

/// Internal owned or borrowed record calls may publish an authenticated Copy
/// record tree. This adds no public descriptor or owning result carrier.
pub(super) fn owned_input_copy_result_is_admitted(
    function: &hir::ResolvedFunction,
    declarations: &hir::DeclarationIndex,
) -> bool {
    if !function.params.iter().any(|parameter| {
        matches!(
            parameter.ownership,
            hir::OwnershipMode::Own | hir::OwnershipMode::Borrow
        ) && is_admitted_owned_byte_record(declarations, &parameter.ty)
    }) || !record_construction_is_admitted(declarations, &function.return_type)
        || is_admitted_owned_byte_record(declarations, &function.return_type)
    {
        return false;
    }
    let mut pending = vec![&function.return_type];
    let mut seen = BTreeSet::new();
    while let Some(ty) = pending.pop() {
        if super::is_admitted_resolved_scalar(ty) {
            continue;
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            return false;
        };
        if !arguments.is_empty()
            || !declarations
                .declaration(declaration)
                .is_some_and(|item| item.kind == hir::DeclarationKind::Record)
        {
            return false;
        }
        if !seen.insert(declaration) {
            continue;
        }
        let Some(fields) = declarations.record_fields(declaration) else {
            return false;
        };
        pending.extend(fields.iter().map(|field| &field.ty));
    }
    true
}

// --- issue #296 R20: the bounded Copy-scalar variant profile ---------------
//
// A bounded, flat record/variant of Copy scalars
// (`hir::yield_aggregate::bounded_aggregate_refusal`) needs none of this
// module's owned-byte transfer/aliasing machinery: every field is Copy, so
// constructing, matching, and binding one is always a plain copy. These
// three admission predicates and the one runtime binder below are therefore
// independent of (never routed through) `is_admitted_owned_variant`,
// `variant_constructor_is_admitted`, or `variant_pattern_is_admitted`
// above, which this module keeps unchanged.

/// Constructing a bounded, flat Copy-scalar variant by value is admitted,
/// independent of `variant_constructor_is_admitted`'s owned-variant profile.
/// This is what lets a `yields`-declaring function build a variant request
/// or answer inline (`yield Step::Continue { round: seed }`), and it is safe
/// for any other admitted closure for the same reason.
pub(super) fn bc_construct(
    declarations: &hir::DeclarationIndex,
    expression: &hir::ResolvedExpr,
) -> bool {
    if expression.ownership != hir::OwnershipMode::Value
        || !matches!(expression.ty, ResolvedType::Nominal { .. })
        || hir::yield_aggregate::bounded_aggregate_refusal(declarations, &expression.ty).is_err()
    {
        return false;
    }
    let ResolvedType::Nominal {
        declaration: concrete_variant,
        ..
    } = &expression.ty
    else {
        return false;
    };
    let hir::ResolvedExprKind::ConstructVariant {
        variant,
        case,
        fields,
    } = &expression.kind
    else {
        return false;
    };
    if variant != concrete_variant {
        return false;
    }
    let Some(declared_fields) =
        super::concrete_variant_case_fields(declarations, &expression.ty, case)
    else {
        return false;
    };
    if fields.len() != declared_fields.len() {
        return false;
    }
    let mut seen = BTreeSet::new();
    fields.iter().all(|field| {
        let Some(declared_ty) = declared_fields.type_of(&field.field) else {
            return false;
        };
        seen.insert(field.field.clone())
            && field.value.ty == *declared_ty
            && field.value.ownership == hir::OwnershipMode::Value
    })
}

/// Either admission for a variant construction: the bounded Copy-scalar
/// profile above, or the pre-existing owned-variant one
/// (`super::is_admitted_owned_variant`).
pub(super) fn construct_ok(
    declarations: &hir::DeclarationIndex,
    expression: &hir::ResolvedExpr,
) -> bool {
    super::is_admitted_owned_variant(declarations, &expression.ty)
        || super::variant_admission::is_admitted_copy_scalar_variant(declarations, &expression.ty)
        || bc_construct(declarations, expression)
}

/// A `match` over a bounded, flat Copy-scalar variant is admitted by value,
/// exhaustively, with one arm per declared case and a plain value binding
/// for each of that case's own fields -- the shape a bounded aggregate
/// `yields` answer's own suffix needs to branch on (`match answer {
/// Step::Continue { round: round } => ..., ... }`), independent of
/// `variant_pattern_is_admitted`'s owned-variant profile for the same
/// reason `bc_construct` is.
pub(super) fn bc_match(
    declarations: &hir::DeclarationIndex,
    mode: hir::ResolvedMatchMode,
    ty: &ResolvedType,
    arms: &[hir::ResolvedMatchArm],
) -> bool {
    if mode != hir::ResolvedMatchMode::Value
        || arms.is_empty()
        || !matches!(ty, ResolvedType::Nominal { .. })
        || hir::yield_aggregate::bounded_aggregate_refusal(declarations, ty).is_err()
    {
        return false;
    }
    let ResolvedType::Nominal {
        declaration: expected_variant,
        ..
    } = ty
    else {
        return false;
    };
    let Some(declared_cases) = declarations.variant_cases(expected_variant) else {
        return false;
    };
    let mut seen_cases = BTreeSet::new();
    for arm in arms {
        if arm.guard.is_some() {
            return false;
        }
        let Some(patterns) = arm_case_patterns(&arm.pattern) else {
            return false;
        };
        for pattern in patterns {
            let hir::ResolvedMatchPattern::Variant {
                variant,
                case,
                fields,
            } = pattern
            else {
                return false;
            };
            if variant != expected_variant || !seen_cases.insert(case.clone()) {
                return false;
            }
            let Some(declared_fields) = super::concrete_variant_case_fields(declarations, ty, case)
            else {
                return false;
            };
            if fields.len() != declared_fields.len() {
                return false;
            }
            let mut seen_fields = BTreeSet::new();
            for field in fields {
                let Some(declared_ty) = declared_fields.type_of(&field.field) else {
                    return false;
                };
                if !seen_fields.insert(field.field.clone())
                    || field.binding.ty != *declared_ty
                    || field.binding.ownership != hir::OwnershipMode::Value
                {
                    return false;
                }
            }
        }
    }
    seen_cases.len() == declared_cases.len()
        && declared_cases
            .iter()
            .all(|case| seen_cases.contains(&case.id))
}

/// Either admission for a `match`: the bounded Copy-scalar profile above, or
/// the pre-existing owned-variant one (`super::variant_pattern_is_admitted`).
pub(super) fn variant_ok(
    declarations: &hir::DeclarationIndex,
    mode: hir::ResolvedMatchMode,
    ty: &ResolvedType,
    arms: &[hir::ResolvedMatchArm],
) -> bool {
    bc_match(declarations, mode, ty, arms)
        || super::variant_pattern_is_admitted(declarations, mode, ty, arms)
}

/// The runtime counterpart of [`bc_match`]:
/// every field of a bounded Copy-scalar variant's active case is itself an
/// admitted Copy scalar, so binding it is a plain copy through the
/// evaluator's own [`Evaluator::clone_value`] -- never the owned-byte
/// profile's unique-ownership transfer or borrow aliasing.
pub(super) fn bc_bind_fields(
    evaluator: &mut Evaluator<'_>,
    declared_fields: &super::ConcreteVariantCaseFields<'_>,
    fields: &[hir::ResolvedMatchPatternField],
    variant: &OwnedVariantValue,
) -> Result<Vec<(ValueId, Value)>, Flow> {
    let mut bindings = Vec::with_capacity(fields.len());
    for field in fields {
        let declared_ty = declared_fields.type_of(&field.field).ok_or(Flow::Guard(
            "bounded copy variant pattern references an unauthenticated field",
        ))?;
        let value = variant.fields.get(&field.field).ok_or(Flow::Guard(
            "bounded copy variant pattern references an absent payload",
        ))?;
        if !evaluator.value_has_type(value, declared_ty) {
            return Err(Flow::Guard(
                "bounded copy variant payload type changed before binding",
            ));
        }
        bindings.push((field.binding.id.clone(), evaluator.clone_value(value)?));
    }
    Ok(bindings)
}

/// The case patterns one arm of a variant match selects on: the arm's own
/// case pattern, or every alternative of an or-pattern over payload-free
/// cases. `None` for every other arm shape.
pub(super) fn arm_case_patterns(
    pattern: &hir::ResolvedMatchPattern,
) -> Option<&[hir::ResolvedMatchPattern]> {
    match pattern {
        hir::ResolvedMatchPattern::Variant { .. } => Some(std::slice::from_ref(pattern)),
        hir::ResolvedMatchPattern::Or(alternatives) if pattern.variant_cases().is_some() => {
            Some(alternatives)
        }
        _ => None,
    }
}

impl Evaluator<'_> {
    pub(super) fn borrow_nominal_call_argument(
        &mut self,
        environment: &Environment,
        argument: &hir::ResolvedExpr,
    ) -> Result<Value, Flow> {
        let hir::ResolvedExprKind::Place(place) = &argument.kind else {
            return Err(Flow::Guard(
                "borrowed record call argument is not an exact place",
            ));
        };
        if !place.projections.is_empty()
            && !hir::owned_collection_record::projected_map_field(
                self.declarations,
                place,
                &argument.ty,
            )
            && !(hir::owned_collection_record::vector(self.declarations, &argument.ty)
                && hir::owned_collection_record::projected_field(
                    self.declarations,
                    place,
                    &argument.ty,
                ))
        {
            return Err(Flow::Guard(
                "borrowed vector call field path is unauthenticated",
            ));
        }
        self.lookup_place(environment, place)?
            .ok_or(Flow::Guard("borrowed record call owner is unavailable"))
    }
}
