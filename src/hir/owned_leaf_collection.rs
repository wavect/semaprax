//! Authenticated, target-neutral layout of the additive owned-leaf Vec slice.
//!
//! This descriptor does not widen the frozen two-Bytes record predicate or
//! primitive `Vec<Bytes>` operation set. Call sites choose admission separately.
use super::{
    DeclarationIndex, DeclarationKind, IdentityOrigin, ResolvedFieldDeclaration, ResolvedType,
};

pub(crate) const MAX_FIELDS: usize = 8;
/// Every field may own its data.
pub(crate) const MAX_OWNED_FIELDS: usize = MAX_FIELDS;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OwnedLeafKind {
    String,
    Bytes,
    /// A whole `Vec` of one Copy scalar: one row of a nested vector, or one
    /// field of a record.
    ScalarVec,
}

/// Whether a record element may own a vector of flat Copy records.
pub(crate) const RECORD_ROWS: bool = true;

/// Whether a record element may own a vector of texts, or of flat records of
/// texts and Copy scalars.
pub(crate) const OWNER_ROWS: bool = false;

/// The record that `ty` is a vector of, where a record element may own such a
/// vector. Like a vector of scalars its payload is one run of words that owns
/// nothing, so the glue of a [`OwnedLeafKind::ScalarVec`] moves, copies and
/// releases it. For one that owns texts see [`owner_rows`].
pub(crate) fn record_rows<'t>(
    index: &DeclarationIndex,
    ty: &'t ResolvedType,
) -> Option<&'t ResolvedType> {
    rows_of(ty).filter(|element| super::copy_record_collection::admitted(index, element))
}

fn rows_of(ty: &ResolvedType) -> Option<&ResolvedType> {
    match ty {
        ResolvedType::Nominal {
            declaration,
            arguments,
        } if RECORD_ROWS && declaration.as_str() == crate::prelude::VEC_ID => {
            match arguments.as_slice() {
                [element] => Some(element),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The element of `ty` where that is a vector whose elements own texts and which
/// a record element may own. It is one [`OwnedLeafKind::ScalarVec`] too, but its
/// release and its copy go through its elements. These own nothing but texts, no
/// bytes and no collection, so the engines go one level down and no further.
pub(crate) fn owner_rows<'t>(
    index: &DeclarationIndex,
    ty: &'t ResolvedType,
) -> Option<&'t ResolvedType> {
    rows_of(ty).filter(|element| OWNER_ROWS && text_element(index, element))
}

fn text_element(index: &DeclarationIndex, element: &ResolvedType) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = element
    else {
        return *element == ResolvedType::String;
    };
    arguments.is_empty()
        && index.declaration(declaration).is_some_and(|declared| {
            declared.kind == DeclarationKind::Record
                && declared.identity_origin == IdentityOrigin::Explicit
        })
        && index
            .type_parameters(declaration)
            .is_some_and(|parameters| parameters.is_empty())
        && index.record_fields(declaration).is_some_and(|fields| {
            holds_texts(fields)
                && fields.iter().all(|field| {
                    index
                        .declaration(&field.id)
                        .is_some_and(|declared| valid_field_identity(declaration, field, declared))
                })
        })
}

/// Whether `fields` are texts and Copy scalars with one text at least. The fields
/// of a record that holds a vector of itself are not, so nothing recurs.
fn holds_texts(fields: &[ResolvedFieldDeclaration]) -> bool {
    (1..=MAX_FIELDS).contains(&fields.len())
        && fields.iter().any(|field| field.ty == ResolvedType::String)
        && fields.iter().all(|field| {
            field.ty == ResolvedType::String
                || crate::vec_ops::resolved_element_is_admitted(&field.ty)
        })
}

/// [`text_element`], paid.
fn text_element_with_work(
    index: &dyn super::renewal_probes::Index,
    element: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<bool, ()> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = element
    else {
        return Ok(*element == ResolvedType::String);
    };
    let Some(declared) = index.declaration(declaration, work)? else {
        return Ok(false);
    };
    if !arguments.is_empty()
        || declared.kind != DeclarationKind::Record
        || declared.identity_origin != IdentityOrigin::Explicit
        || !index
            .parameters(declaration, work)?
            .is_some_and(|parameters| parameters.is_empty())
    {
        return Ok(false);
    }
    let Some(fields) = index.fields(declaration, work)? else {
        return Ok(false);
    };
    super::renewal_probes::units(work, fields.len())?;
    if !holds_texts(fields) {
        return Ok(false);
    }
    for field in fields {
        let Some(declared) = index.declaration(&field.id, work)? else {
            return Ok(false);
        };
        super::renewal_probes::units(work, field.id.as_str().len())?;
        if !valid_field_identity(declaration, field, declared) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A vector that a record element owns in a field.
fn row_vector(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    crate::vec_ops::resolved_copy_vec(ty)
        || record_rows(index, ty).is_some()
        || owner_rows(index, ty).is_some()
}

fn row_vector_with_work(
    index: &dyn super::renewal_probes::Index,
    ty: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<bool, ()> {
    if crate::vec_ops::resolved_copy_vec(ty) {
        return Ok(true);
    }
    match rows_of(ty) {
        Some(element) => Ok(
            super::copy_record_collection::fields_with_work(index, element, work)?.is_some()
                || OWNER_ROWS && text_element_with_work(index, element, work)?,
        ),
        None => Ok(false),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct OwnedField {
    pub(crate) index: usize,
    pub(crate) kind: OwnedLeafKind,
}

/// Positions are declaration positions, never owner IDs or physical handles.
/// The record declares its own `@id`; a field may keep its automatic identity,
/// as in Copy-record collections, because no layout position depends on it. An
/// origin that contradicts the identity is a forgery and has no layout.
/// A record with a `ScalarVec` field needs an `@id` on every field instead:
/// that is the rule of every record that owns a vector.
/// `fields == None` denotes primitive String or a Copy-scalar Vec row; its
/// sole leaf has position zero and `owned_fields[0]` names which one.
#[derive(Clone, Copy)]
pub(crate) struct ElementLayout<'a> {
    pub(crate) fields: Option<&'a [ResolvedFieldDeclaration]>,
    pub(crate) owned_fields: [Option<OwnedField>; MAX_OWNED_FIELDS],
    pub(crate) owned_count: usize,
    pub(crate) scalar_count: usize,
}

impl ElementLayout<'_> {
    /// Whether a record element owns a vector in one of its fields.
    pub(crate) fn holds_rows(self) -> bool {
        self.fields.is_some()
            && self
                .owned_fields
                .iter()
                .flatten()
                .any(|field| field.kind == OwnedLeafKind::ScalarVec)
    }

    /// The elements one vector holds. A `Bytes` or a row keeps the bound that
    /// the contract names.
    pub(crate) fn capacity(self) -> u64 {
        let texts = self
            .owned_fields
            .iter()
            .flatten()
            .all(|field| field.kind == OwnedLeafKind::String);
        if texts {
            crate::vec_ops::element_limit(self.scalar_count as u64, self.owned_count as u64)
        } else {
            self.contract_capacity()
        }
    }

    /// The bound that the layout identity and the contract name.
    pub(crate) fn contract_capacity(self) -> u64 {
        // Preserve the existing independent scalar-storage and owned-carrier
        // envelopes. Payload contents retain their ordinary String/Bytes caps.
        let scalar = if self.scalar_count == 0 {
            crate::vec_ops::MAX_CAPACITY
        } else {
            crate::vec_ops::MAX_CAPACITY / self.scalar_count as u64
        };
        let owned = crate::vec_ops::MAX_OWNED_PAYLOAD_BYTES
            / (self.owned_count as u64 * crate::vec_ops::OWNED_PAYLOAD_BYTES_PER_ELEMENT);
        crate::vec_ops::MAX_CAPACITY.min(scalar).min(owned)
    }
}

/// The elements that are one owned leaf themselves rather than a record of
/// leaves. A row's scalar element stays outside the leaf inventory: dropping
/// the row settles its storage and nothing inside it owns anything.
fn whole_leaf(element: &ResolvedType) -> Option<ElementLayout<'static>> {
    let kind = if *element == ResolvedType::String {
        OwnedLeafKind::String
    } else if crate::vec_ops::resolved_copy_vec(element) {
        OwnedLeafKind::ScalarVec
    } else {
        return None;
    };
    let mut owned_fields = [None; MAX_OWNED_FIELDS];
    owned_fields[0] = Some(OwnedField { index: 0, kind });
    Some(ElementLayout {
        fields: None,
        owned_fields,
        owned_count: 1,
        scalar_count: 0,
    })
}

pub(crate) fn layout<'a>(
    index: &'a DeclarationIndex,
    element: &ResolvedType,
) -> Option<ElementLayout<'a>> {
    if let Some(layout) = whole_leaf(element) {
        return Some(layout);
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = element
    else {
        return None;
    };
    if !arguments.is_empty() {
        return None;
    }
    record_layout(index, declaration)
}

/// Whether every field of a record that owns a vector declares its own `@id`.
fn vector_fields_named(index: &DeclarationIndex, fields: &[ResolvedFieldDeclaration]) -> bool {
    fields.iter().all(|field| {
        index
            .declaration(&field.id)
            .is_some_and(|field| field.identity_origin == IdentityOrigin::Explicit)
    })
}

// A parsed automatic field ID includes the complete record ID and field
// name. A forged origin on an unrelated explicit ID must not grant admission.
fn valid_field_identity(
    record: &super::DeclarationId,
    field: &ResolvedFieldDeclaration,
    declared: &super::Declaration,
) -> bool {
    if declared.kind != DeclarationKind::Field {
        return false;
    }
    match declared.identity_origin {
        IdentityOrigin::Explicit => true,
        IdentityOrigin::Automatic => {
            field
                .id
                .as_str()
                .strip_prefix("auto:field:")
                .and_then(|id| id.strip_prefix(record.as_str()))
                .and_then(|suffix| suffix.strip_prefix('.'))
                == Some(field.name.as_str())
        }
        IdentityOrigin::CompilerOwned => false,
    }
}

pub(super) fn record_layout<'a>(
    index: &'a DeclarationIndex,
    declaration: &super::DeclarationId,
) -> Option<ElementLayout<'a>> {
    let declared = index.declaration(declaration)?;
    if declared.kind != DeclarationKind::Record
        || declared.identity_origin != IdentityOrigin::Explicit
        || !index.type_parameters(declaration)?.is_empty()
    {
        return None;
    }
    let fields = index.record_fields(declaration)?;
    if !(1..=MAX_FIELDS).contains(&fields.len()) {
        return None;
    }
    let mut owned_fields = [None; MAX_OWNED_FIELDS];
    let mut owned_count = 0;
    let mut scalar_count = 0;
    for (position, field) in fields.iter().enumerate() {
        let declared_field = index.declaration(&field.id)?;
        if !valid_field_identity(declaration, field, declared_field) {
            return None;
        }
        let kind = match field.ty {
            ResolvedType::String => Some(OwnedLeafKind::String),
            ResolvedType::Bytes => Some(OwnedLeafKind::Bytes),
            _ if row_vector(index, &field.ty) => Some(OwnedLeafKind::ScalarVec),
            _ if crate::vec_ops::resolved_element_is_admitted(&field.ty) => {
                scalar_count += 1;
                None
            }
            _ => return None,
        };
        if kind == Some(OwnedLeafKind::ScalarVec) && !vector_fields_named(index, fields) {
            return None;
        }
        if let Some(kind) = kind {
            *owned_fields.get_mut(owned_count)? = Some(OwnedField {
                index: position,
                kind,
            });
            owned_count += 1;
        }
    }
    (owned_count != 0).then_some(ElementLayout {
        fields: Some(fields),
        owned_fields,
        owned_count,
        scalar_count,
    })
}

pub(crate) fn layout_with_work<'a>(
    index: &'a dyn super::renewal_probes::Index,
    element: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<Option<ElementLayout<'a>>, ()> {
    if let Some(layout) = whole_leaf(element) {
        return Ok(Some(layout));
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = element
    else {
        return Ok(None);
    };
    let Some(declared) = index.declaration(declaration, work)? else {
        return Ok(None);
    };
    if !arguments.is_empty()
        || declared.kind != DeclarationKind::Record
        || declared.identity_origin != IdentityOrigin::Explicit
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
    let mut owned_fields = [None; MAX_OWNED_FIELDS];
    let mut owned_count = 0;
    let mut scalar_count = 0;
    for (position, field) in fields.iter().enumerate() {
        super::renewal_probes::units(work, 3)?;
        let Some(declared_field) = index.declaration(&field.id, work)? else {
            return Ok(None);
        };
        if declared_field.identity_origin == IdentityOrigin::Automatic {
            super::renewal_probes::units(work, field.id.as_str().len())?;
        }
        if !valid_field_identity(declaration, field, declared_field) {
            return Ok(None);
        }
        let rows = row_vector_with_work(index, &field.ty, work)?;
        let kind = match field.ty {
            ResolvedType::String => Some(OwnedLeafKind::String),
            ResolvedType::Bytes => Some(OwnedLeafKind::Bytes),
            _ if rows => Some(OwnedLeafKind::ScalarVec),
            _ if crate::vec_ops::resolved_element_is_admitted(&field.ty) => {
                scalar_count += 1;
                None
            }
            _ => return Ok(None),
        };
        if kind == Some(OwnedLeafKind::ScalarVec) {
            for named in fields {
                super::renewal_probes::units(work, 1)?;
                if index
                    .declaration(&named.id, work)?
                    .is_none_or(|named| named.identity_origin != IdentityOrigin::Explicit)
                {
                    return Ok(None);
                }
            }
        }
        if let Some(kind) = kind {
            let Some(slot) = owned_fields.get_mut(owned_count) else {
                return Ok(None);
            };
            *slot = Some(OwnedField {
                index: position,
                kind,
            });
            owned_count += 1;
        }
    }
    Ok((owned_count != 0).then_some(ElementLayout {
        fields: Some(fields),
        owned_fields,
        owned_count,
        scalar_count,
    }))
}

/// Same short-circuit family order as vec_operation_admitted/runtime_element.
/// Current-key probes belong to the caller's existing phase work account.
pub(crate) fn operation_with_work(
    index: &dyn super::renewal_probes::Index,
    op: crate::vec_ops::VecOp,
    element: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<bool, ()> {
    super::renewal_probes::units(work, 1)?;
    if op == crate::vec_ops::VecOp::StrAt {
        return Ok(*element == ResolvedType::String);
    }
    if crate::vec_ops::resolved_operation_element_is_admitted(op, element) {
        return Ok(true);
    }
    if !op.owned_leaf_only()
        && super::copy_record_collection::fields_with_work(index, element, work)?.is_some()
    {
        return Ok(true);
    }
    if op.admits_variant_row()
        && super::copy_record_collection::variant_with_work(index, element, work)?
    {
        return Ok(true);
    }
    if super::owned_record_collection::admits_vec_operation(op)
        && super::owned_record_collection::element_with_work(index, element, work)?
    {
        return Ok(true);
    }
    Ok(op.admits_owned_leaf()
        && op.admits_row(crate::vec_ops::resolved_copy_vec(element))
        && layout_with_work(index, element, work)?
            .is_some_and(|layout| op.admits_row_fields(layout.holds_rows())))
}
pub(crate) fn runtime_with_work(
    index: &dyn super::renewal_probes::Index,
    element: &ResolvedType,
    work: &mut super::renewal_probes::Work<'_>,
) -> Result<bool, ()> {
    Ok(layout_with_work(index, element, work)?.is_some()
        || super::owned_record_collection::element_with_work(index, element, work)?)
}

pub(crate) fn is_vec(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::VEC_ID
        && matches!(arguments.as_slice(), [element] if layout(index, element).is_some()))
}

pub(crate) fn admits_operation(
    index: &DeclarationIndex,
    op: crate::vec_ops::VecOp,
    element: &ResolvedType,
) -> bool {
    op.admits_owned_leaf()
        && op.admits_row(crate::vec_ops::resolved_copy_vec(element))
        && layout(index, element).is_some_and(|layout| op.admits_row_fields(layout.holds_rows()))
}

pub(crate) fn copy_or_leaf_admitted(index: &DeclarationIndex, element: &ResolvedType) -> bool {
    super::copy_record_collection::admitted(index, element) || layout(index, element).is_some()
}

/// What a vector stores in one of the two profiles: [`copy_or_leaf_admitted`],
/// or a variant of Copy scalars, which is an element and no record.
pub(crate) fn vec_element_admitted(index: &DeclarationIndex, element: &ResolvedType) -> bool {
    copy_or_leaf_admitted(index, element)
        || super::copy_record_collection::variant_cases(index, element).is_some()
}

pub(crate) fn is_copy_or_leaf_vec(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    super::copy_record_collection::is_vec(index, ty) || is_vec(index, ty)
}

pub(crate) fn vec_operation_admitted(
    index: &DeclarationIndex,
    op: crate::vec_ops::VecOp,
    element: &ResolvedType,
) -> bool {
    if op == crate::vec_ops::VecOp::StrAt {
        return *element == ResolvedType::String;
    }
    crate::vec_ops::resolved_operation_element_is_admitted(op, element)
        || (!op.owned_leaf_only() && super::copy_record_collection::admitted(index, element))
        || (op.admits_variant_row()
            && super::copy_record_collection::variant_cases(index, element).is_some())
        || super::owned_record_collection::admits_vec_operation_element(index, op, element)
        || admits_operation(index, op, element)
}

/// Shared runtime admission preserves the older independently owned profile.
pub(crate) fn runtime_element(index: &DeclarationIndex, element: &ResolvedType) -> bool {
    layout(index, element).is_some()
        || super::owned_record_collection::is_admitted_owned_record_collection_element(
            index, element,
        )
}

/// The elements that `Iter` hands out. A record that owns a vector is read by
/// index: an iterator does not move one out yet.
pub(crate) fn iterator_element(index: &DeclarationIndex, element: &ResolvedType) -> bool {
    runtime_element(index, element)
        && layout(index, element).is_none_or(|layout| !layout.holds_rows())
}

pub(crate) fn capacity(index: &DeclarationIndex, element: &ResolvedType) -> u64 {
    layout(index, element).map_or_else(
        || super::copy_record_collection::capacity(index, element),
        |layout| layout.capacity(),
    )
}

/// Conservative static charge for the actual independent Bytes copies.
pub(crate) fn clone_capacity_flow(
    program: &super::ResolvedProgram,
    expression: &super::ResolvedExpr,
) -> Option<crate::byte_data_capacity::CapacityFlow> {
    let super::ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        ..
    } = &expression.kind
    else {
        return None;
    };
    if callee.as_str() != crate::vec_ops::CLONE_AT_ID {
        return None;
    }
    let [element] = type_arguments.as_slice() else {
        return None;
    };
    let layout = layout(&program.declarations, element)?;
    let count = layout
        .owned_fields
        .iter()
        .flatten()
        .filter(|field| field.kind == OwnedLeafKind::Bytes)
        .count();
    Some(clone_byte_flow(expression.id.as_str(), count))
}
pub(crate) fn clone_byte_flow(site: &str, count: usize) -> crate::byte_data_capacity::CapacityFlow {
    crate::byte_data_capacity::CapacityFlow::Sequence(
        (0..count)
            .map(|index| crate::byte_data_capacity::CapacityFlow::BytesCopy {
                site: format!("{site}.owned-clone.{index}"),
                operation: "vec_clone_at",
                conservative_payload_bytes: crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES,
            })
            .collect(),
    )
}

pub(crate) fn function_requires_profile(
    program: &super::ResolvedProgram,
    f: &super::ResolvedFunction,
) -> bool {
    super::workspace_link::stream_owned_function_requires_profile(program, f)
}

/// Independent old-profile replay also checks scalar-signature bodies and
/// materialized callees; a Project source guard is not backend authority.
pub(crate) fn program_requires_profile(program: &super::ResolvedProgram) -> bool {
    program
        .functions
        .iter()
        .chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        )
        .any(|function| function_requires_profile(program, function))
}

/// Retained source modules do not hold a DeclarationIndex. Re-derive the
/// negative old-profile guard from their authenticated declarations instead.
/// Unknown nominal elements fail closed, including imported declarations
/// omitted by an incomplete lookup. No declaration table is cloned.
pub(crate) fn function_requires_profile_by<'a>(
    function: &super::ResolvedFunction,
    lookup: impl Fn(&super::DeclarationId) -> Option<&'a super::ResolvedTypeDeclaration>,
) -> bool {
    fn carrier<'a>(
        ty: &ResolvedType,
        lookup: &impl Fn(&super::DeclarationId) -> Option<&'a super::ResolvedTypeDeclaration>,
    ) -> bool {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            return false;
        };
        if !matches!(
            declaration.as_str(),
            crate::prelude::VEC_PATTERN_ID
                | crate::iterator_ops::ITER_ID
                | crate::iterator_ops::STEP_ID
        ) {
            return arguments.is_empty()
                && lookup(declaration).is_some_and(|item| {
                    matches!(&item.kind, super::ResolvedTypeDeclarationKind::Variant { cases }
                    if cases.iter().flat_map(|case| &case.fields).any(|field|
                        matches!(&field.ty, ResolvedType::Nominal { declaration, .. }
                            if declaration.as_str() == crate::prelude::VEC_ID)
                        && carrier(&field.ty, lookup)))
                });
        }
        let [element] = arguments.as_slice() else {
            return true;
        };
        if *element == ResolvedType::String {
            return true;
        }
        if crate::vec_ops::resolved_vec_element_is_admitted(element) {
            return false;
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = element
        else {
            return true;
        };
        let Some(declared) = lookup(declaration) else {
            return true;
        };
        let super::ResolvedTypeDeclarationKind::Record { fields } = &declared.kind else {
            return true;
        };
        if !arguments.is_empty() || !declared.type_parameters.is_empty() {
            return true;
        }
        let scalar = fields
            .iter()
            .filter(|f| crate::vec_ops::resolved_element_is_admitted(&f.ty))
            .count();
        !((1..=8).contains(&fields.len()) && scalar == fields.len()
            || fields.len() == 3
                && scalar == 1
                && fields
                    .iter()
                    .filter(|f| f.ty == ResolvedType::Bytes)
                    .count()
                    == 2)
    }
    if carrier(&function.return_type, &lookup)
        || function.params.iter().any(|p| carrier(&p.ty, &lookup))
    {
        return true;
    }
    let mut pending = function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
        .collect::<Vec<_>>();
    while let Some(expr) = pending.pop() {
        if carrier(&expr.ty, &lookup)
            || matches!(
                expr.kind,
                super::ResolvedExprKind::VecFieldRead { .. }
                    | super::ResolvedExprKind::RowLoan { .. }
            )
            || matches!(&expr.kind, super::ResolvedExprKind::Call { callee, .. } if crate::vec_ops::by_id(callee.as_str()).is_some_and(|op| op.owned_leaf_only()))
        {
            return true;
        }
        super::push_resolved_expression_children_in_authored_order(expr, &mut pending);
    }
    false
}

#[cfg(test)]
mod tests;

/// Direct owned-field access in a loop still receives ordinary place and loan
/// replay. The field's authenticated owner provides the bounded shape proof.
pub(crate) fn projected_leaf_admitted(
    index: &DeclarationIndex,
    place: &super::Place,
    expected: &ResolvedType,
) -> bool {
    let [super::PlaceProjection::Field(field)] = place.projections.as_slice() else {
        return false;
    };
    let Some(owner) = index
        .declaration(field)
        .and_then(|field| field.owner.as_ref())
    else {
        return false;
    };
    let record = ResolvedType::Nominal {
        declaration: owner.clone(),
        arguments: Vec::new(),
    };
    layout(index, &record).is_some_and(|layout| {
        layout.fields.is_some_and(|fields| {
            fields
                .iter()
                .any(|candidate| &candidate.id == field && &candidate.ty == expected)
        })
    })
}

#[cfg(test)]
#[path = "owned_leaf_collection/native_identity_tests.rs"]
mod native_identity_tests;

#[cfg(test)]
#[path = "owned_leaf_collection/renewal_probes_tests.rs"]
mod renewal_probes_tests;
