//! Independently authenticated flat Copy-record Vec element profile.
use super::projected_string_view::authored;
use super::{
    DeclarationIndex, DeclarationKind, IdentityOrigin, ResolvedFieldDeclaration, ResolvedType,
};
use std::borrow::Cow;

#[cfg(test)]
mod origin_tests;

pub(crate) const MAX_FIELDS: usize = 8;

pub(crate) fn fields<'a>(
    index: &'a DeclarationIndex,
    ty: &ResolvedType,
) -> Option<&'a [ResolvedFieldDeclaration]> {
    authored_fields(index, ty).filter(|fields| {
        fields
            .iter()
            .all(|field| crate::vec_ops::resolved_element_is_admitted(&field.ty))
    })
}

/// Authenticate shape and origins only. Each caller must independently
/// authorize every field type before using a row.
pub(crate) fn authored_fields<'a>(
    index: &'a DeclarationIndex,
    ty: &ResolvedType,
) -> Option<&'a [ResolvedFieldDeclaration]> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    let item = index.declaration(declaration)?;
    if !arguments.is_empty()
        || item.kind != DeclarationKind::Record
        || item.identity_origin != IdentityOrigin::Explicit
        || !index.type_parameters(declaration)?.is_empty()
    {
        return None;
    }
    let fields = index.record_fields(declaration)?;
    if !(1..=MAX_FIELDS).contains(&fields.len())
        || !fields
            .iter()
            .all(|field| index.declaration(&field.id).is_some_and(authored))
    {
        return None;
    }
    Some(fields)
}

/// A concrete generic record may be observed in a value match. This
/// predicate grants no vector storage, ABI or ownership permission.
pub(crate) fn scalar_match_instance(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    if arguments.is_empty()
        || !arguments
            .iter()
            .all(|arg| matches!(arg, ResolvedType::I64 | ResolvedType::Bool))
        || !index
            .type_parameters(declaration)
            .is_some_and(|params| params.len() == arguments.len())
        || !index.declaration(declaration).is_some_and(|item| {
            item.kind == DeclarationKind::Record && item.identity_origin == IdentityOrigin::Explicit
        })
    {
        return false;
    }
    index.record_fields(declaration).is_some_and(|fields| {
        (1..=MAX_FIELDS).contains(&fields.len())
            && fields.iter().all(|field| {
                index.declaration(&field.id).is_some_and(authored)
                    && super::substitute_type(&field.ty, declaration, arguments)
                        .is_ok_and(|ty| crate::vec_ops::resolved_element_is_admitted(&ty))
            })
    })
}

/// A symbolic field must be safe under both legal concrete substitutions.
/// Its parameter belongs to this function even when the record uses a
/// different name for the same position.
pub(crate) fn match_slot(
    index: &DeclarationIndex,
    ty: &ResolvedType,
    owner: &super::DeclarationId,
    count: usize,
) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    count == 1
        && matches!(arguments.as_slice(), [ResolvedType::TypeParameter {
        owner: actual, index: 0
    }] if actual == owner)
        && !index.has_record_invariant(declaration)
        && [ResolvedType::Bool, ResolvedType::I64]
            .into_iter()
            .all(|arg| {
                super::substitute_type(ty, owner, &[arg])
                    .is_ok_and(|instance| scalar_match_instance(index, &instance))
            })
}

pub(crate) fn match_profile(
    index: &DeclarationIndex,
    template: &super::ResolvedFunctionTemplate,
) -> bool {
    use super::{OwnershipMode, ResolvedExprKind, ResolvedMatchMode, ResolvedMatchPattern};
    let [input] = template.params.as_slice() else {
        return false;
    };
    if input.ownership != OwnershipMode::Value
        || !template.effects.is_empty()
        || !match_slot(
            index,
            &input.ty,
            &template.id,
            template.type_parameters.len(),
        )
        || !matches!(&template.return_type, ResolvedType::TypeParameter { owner, index: 0 } if owner == &template.id)
    {
        return false;
    }
    let ResolvedExprKind::Block { statements, tail } = &template.body.kind else {
        return false;
    };
    let ResolvedExprKind::Match {
        mode: ResolvedMatchMode::Value,
        scrutinee,
        arms,
    } = &tail.kind
    else {
        return false;
    };
    let [arm] = arms.as_slice() else { return false };
    statements.is_empty()
        && scrutinee.ty == input.ty
        && scrutinee.ownership == OwnershipMode::Value
        && matches!(&scrutinee.kind, ResolvedExprKind::Place(place)
            if place.root == input.id && place.projections.is_empty())
        && arm.guard.is_none()
        && matches!(&arm.pattern, ResolvedMatchPattern::Record {fields, ..} if fields.iter()
            .all(|field| matches!(field.pattern, super::ResolvedRecordMatchFieldPattern::Binding(_))))
}

pub(crate) fn fields_with_work<'a>(
    index: &'a dyn super::renewal_probes::Index,
    ty: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<Option<&'a [ResolvedFieldDeclaration]>, ()> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return Ok(None);
    };
    let Some(item) = index.declaration(declaration, work)? else {
        return Ok(None);
    };
    if !arguments.is_empty()
        || item.kind != DeclarationKind::Record
        || item.identity_origin != IdentityOrigin::Explicit
        || !index
            .parameters(declaration, work)?
            .is_some_and(|parameters| parameters.is_empty())
    {
        return Ok(None);
    }
    let Some(fields) = index.fields(declaration, work)? else {
        return Ok(None);
    };
    if !(1..=MAX_FIELDS).contains(&fields.len()) {
        return Ok(None);
    }
    for field in fields {
        super::renewal_probes::units(work, 1)?;
        if !crate::vec_ops::resolved_element_is_admitted(&field.ty)
            || !index.declaration(&field.id, work)?.is_some_and(authored)
        {
            return Ok(None);
        }
    }
    Ok(Some(fields.as_slice()))
}

pub(crate) fn admitted(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    fields(index, ty).is_some()
}

/// The cases of a variant that a vector can store in the rows of words of
/// this profile (#3055): a declared variant without type parameters whose
/// every payload is a Copy scalar. A row is the number of the case and then
/// one word for each payload of each case, in the order of the declaration,
/// so its width is [`variant_width`] and at most [`MAX_FIELDS`]. A word of a
/// case that the value is not holds zero. `Option<S>` of a Copy scalar `S`
/// has the row of its two cases, the case and the value, two words
/// ([`option_row`]). A payload that names the variant itself is a node of
/// `recursive_variants`: its word is the address of the node, which lives until
/// the call of the host returns and so longer than any vector. `Result`,
/// another variant with type parameters, and a variant with a text, a node of
/// another variant or another aggregate have no such row.
///
/// [`admitted`] answers for a record, which is also a value that other rules
/// ask about; [`element`] answers for what a vector stores.
pub(crate) fn variant_cases<'a>(
    index: &'a DeclarationIndex,
    ty: &ResolvedType,
) -> Option<Cow<'a, [super::ResolvedVariantCaseDeclaration]>> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    if let Some(argument) = option_argument(declaration, arguments) {
        return option_row(index.variant_cases(declaration)?, argument).map(Cow::Owned);
    }
    let item = index.declaration(declaration)?;
    if !VARIANT_ROWS
        || !arguments.is_empty()
        || item.kind != DeclarationKind::Variant
        || !authored(item)
        || !index.type_parameters(declaration)?.is_empty()
    {
        return None;
    }
    let cases = index.variant_cases(declaration)?;
    let mut payloads = cases.iter().flat_map(|case| &case.fields);
    if cases.is_empty()
        || variant_width(cases) > MAX_FIELDS
        || payloads.any(|field| !payload_word(ty, &field.ty))
    {
        return None;
    }
    Some(Cow::Borrowed(cases))
}

/// The argument of `Option<S>` for a Copy scalar `S`, the one instance of a
/// variant with a type parameter that a vector stores.
fn option_argument<'a>(
    declaration: &super::DeclarationId,
    arguments: &'a [ResolvedType],
) -> Option<&'a ResolvedType> {
    match arguments {
        [argument]
            if VARIANT_ROWS
                && declaration.as_str() == crate::prelude::OPTION_ID
                && crate::vec_ops::resolved_element_is_admitted(argument) =>
        {
            Some(argument)
        }
        _ => None,
    }
}

/// The cases of `Option` with `argument` for its type parameter. A payload
/// that is anything but that parameter gives no row.
fn option_row(
    cases: &[super::ResolvedVariantCaseDeclaration],
    argument: &ResolvedType,
) -> Option<Vec<super::ResolvedVariantCaseDeclaration>> {
    let mut cases = cases.to_vec();
    for field in cases.iter_mut().flat_map(|case| &mut case.fields) {
        if !matches!(field.ty, ResolvedType::TypeParameter { index: 0, .. }) {
            return None;
        }
        field.ty = argument.clone();
    }
    (!cases.is_empty() && variant_width(&cases) <= MAX_FIELDS).then_some(cases)
}

/// Whether a vector stores a variant (#3055). With `false` every query about
/// a variant row answers as before the rows existed.
pub(crate) const VARIANT_ROWS: bool = true;

/// What a vector of this profile stores: a flat Copy record or a variant of
/// Copy scalars.
pub(crate) fn element(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    admitted(index, ty) || variant_cases(index, ty).is_some()
}

/// The words of one element: the fields of a record, or the row of a variant.
pub(crate) fn width(index: &DeclarationIndex, ty: &ResolvedType) -> Option<usize> {
    fields(index, ty)
        .map(<[_]>::len)
        .or_else(|| variant_cases(index, ty).map(|cases| variant_width(&cases)))
}

/// [`element`] under a work account.
pub(crate) fn element_with_work(
    index: &dyn super::renewal_probes::Index,
    ty: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<bool, ()> {
    Ok(fields_with_work(index, ty, work)?.is_some() || variant_with_work(index, ty, work)?)
}

/// Whether [`variant_cases`] has an answer, under a work account.
pub(crate) fn variant_with_work(
    index: &dyn super::renewal_probes::Index,
    ty: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<bool, ()> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return Ok(false);
    };
    if let Some(argument) = option_argument(declaration, arguments) {
        super::renewal_probes::units(work, 1)?;
        return Ok(index
            .cases(declaration, work)?
            .is_some_and(|cases| option_row(cases, argument).is_some()));
    }
    if !VARIANT_ROWS || !arguments.is_empty() {
        return Ok(false);
    }
    let Some(item) = index.declaration(declaration, work)? else {
        return Ok(false);
    };
    if item.kind != DeclarationKind::Variant
        || !authored(item)
        || !index
            .parameters(declaration, work)?
            .is_some_and(|parameters| parameters.is_empty())
    {
        return Ok(false);
    }
    let Some(cases) = index.cases(declaration, work)? else {
        return Ok(false);
    };
    if cases.is_empty() || variant_width(cases) > MAX_FIELDS {
        return Ok(false);
    }
    for field in cases.iter().flat_map(|case| &case.fields) {
        super::renewal_probes::units(work, 1)?;
        if !payload_word(ty, &field.ty) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a payload of the variant `element` is one word of its row: a Copy
/// scalar, or a node of `element` itself ([`node_word`]).
fn payload_word(element: &ResolvedType, payload: &ResolvedType) -> bool {
    crate::vec_ops::resolved_element_is_admitted(payload) || node_word(element, payload)
}

/// Whether a payload of the variant `element` refers to a node of that
/// variant, so that its word in a row is the address of the node. A variant
/// that names itself in a case is a recursive variant by that case alone.
pub(crate) fn node_word(element: &ResolvedType, payload: &ResolvedType) -> bool {
    payload == element
        && matches!(payload, ResolvedType::Nominal { arguments, .. } if arguments.is_empty())
}

/// The words of one row of a variant: the case, then every payload.
pub(crate) fn variant_width(cases: &[super::ResolvedVariantCaseDeclaration]) -> usize {
    1 + cases.iter().map(|case| case.fields.len()).sum::<usize>()
}

/// The word of the payload `field` of the case at `case`, counted in the row.
pub(crate) fn variant_word(
    cases: &[super::ResolvedVariantCaseDeclaration],
    case: usize,
    field: usize,
) -> usize {
    1 + cases[..case]
        .iter()
        .map(|earlier| earlier.fields.len())
        .sum::<usize>()
        + field
}

/// A record without type arguments that has at least one field and whose
/// every field is a Copy scalar. It reads the declared fields only, never a
/// computed type fact, so the walks that compute those facts may ask it.
#[allow(dead_code)] // Issue #3018: joined by the fact walks, layouts and checks in later steps.
pub(crate) fn flat_copy_record(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
    if arguments.is_empty()
        && index.declaration(declaration).map(|item| item.kind)
            == Some(DeclarationKind::Record)
        && index.record_fields(declaration).is_some_and(|fields| {
            fields.iter().all(|field| super::is_scalar_resolved_type(&field.ty))
        }))
        && reassignable(index, ty)
}

/// Whether `Option` or `Result` may carry `argument`: what
/// `hir::variant_argument` admits, or a [`flat_copy_record`]. Such an instance
/// stays a plain Copy tagged union with no cleanup-plan leaf. A declared
/// generic variant keeps `i64` and `bool`.
#[allow(dead_code)] // Issue #3018: see `flat_copy_record`.
pub(crate) fn outcome_argument(
    index: &DeclarationIndex,
    declaration: &super::DeclarationId,
    argument: &ResolvedType,
) -> bool {
    crate::hir::variant_argument(declaration, argument)
        || (matches!(
            declaration.as_str(),
            crate::prelude::OPTION_ID | crate::prelude::RESULT_ID
        ) && flat_copy_record(index, argument))
}

pub(crate) const REASSIGNMENT_REFUSAL: &str = "whole-value assignment supports only Copy scalars, and Copy records, classes or variants whose every field is a Copy scalar";

/// Copy Aggregate Reassignment (`docs/EXPLICIT-MUTATION-V1.md`): a record with
/// at least one field, or a variant, whose every direct field is a Copy scalar
/// after type substitution, or a class whose every field, inherited ones
/// included, is a Copy scalar. A field of a record may be a [`scalar_variant`]
/// too. Other nested aggregates and the field-less
/// compiler-owned carriers (`Vec`, `Box`, `Iter`, `List`) are not admitted.
pub(crate) fn reassignable(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    let scalar = |field: &ResolvedFieldDeclaration| match &field.ty {
        ResolvedType::TypeParameter { index, .. } => arguments
            .get(*index as usize)
            .is_some_and(super::is_scalar_resolved_type),
        ty => super::is_scalar_resolved_type(ty),
    };
    match index.declaration(declaration).map(|item| item.kind) {
        Some(DeclarationKind::Record) => index.record_fields(declaration).is_some_and(|fields| {
            !fields.is_empty()
                && fields
                    .iter()
                    .all(|field| scalar(field) || scalar_variant(index, &field.ty))
        }),
        Some(DeclarationKind::Variant) => index.variant_cases(declaration).is_some_and(|cases| {
            cases
                .iter()
                .flat_map(|case| &case.fields)
                .all(|field| scalar(field) || crate::recursive_variants::refers(index, &field.ty))
        }),
        // The members of a class include the inherited ones.
        Some(DeclarationKind::Class) => {
            arguments.is_empty()
                && index
                    .record_fields(declaration)
                    .is_some_and(|fields| !fields.is_empty() && fields.iter().all(scalar))
        }
        _ => false,
    }
}

/// A variant without type arguments whose every payload is a Copy scalar or a
/// node (`recursive_variants`).
fn scalar_variant(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
    if arguments.is_empty()
        && index.declaration(declaration).map(|item| item.kind)
            == Some(DeclarationKind::Variant)
        && index.variant_cases(declaration).is_some_and(|cases| {
            cases
                .iter()
                .flat_map(|case| &case.fields)
                .all(|field| {
                    super::is_scalar_resolved_type(&field.ty)
                        || crate::recursive_variants::refers(index, &field.ty)
                })
        }))
}

pub(crate) fn is_vec(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::VEC_ID
        && matches!(arguments.as_slice(), [item] if element(index, item)))
}

pub(crate) fn capacity(index: &DeclarationIndex, ty: &ResolvedType) -> u64 {
    if *ty == ResolvedType::Bytes {
        return crate::vec_ops::MAX_CAPACITY;
    }
    let scalars = width(index, ty).unwrap_or(1);
    crate::vec_ops::element_limit(scalars as u64, 0)
}

pub(crate) fn program_uses(program: &super::ResolvedProgram) -> bool {
    crate::program_scope::fact(
        program,
        crate::program_scope::Fact::CopyRecordCollection,
        || {
            let uses = |ty: &ResolvedType| {
                is_vec(&program.declarations, ty)
                    || super::collection_outcome::admitted(&program.declarations, ty)
            };
            program
                .functions
                .iter()
                .chain(program.function_instances.iter().map(|i| &i.function))
                .any(|f| {
                    if f.params.iter().any(|p| uses(&p.ty)) || uses(&f.return_type) {
                        return true;
                    }
                    let mut pending = std::iter::once(&f.body)
                        .chain(f.requires.iter())
                        .chain(f.ensures.iter())
                        .collect::<Vec<_>>();
                    while let Some(expression) = pending.pop() {
                        if uses(&expression.ty) {
                            return true;
                        }
                        super::push_resolved_expression_children_in_authored_order(
                            expression,
                            &mut pending,
                        );
                    }
                    false
                })
        },
    )
}

/// Help for a whole-value assignment that is refused.
pub(crate) const REASSIGNMENT_HELP: &str = "bind the new value to a fresh name, as in `let next = counter.bumped(2);`, or assign one field: `counter.value = counter.value + 2;`";
