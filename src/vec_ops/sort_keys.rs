//! Versioned finite key descriptors. A reserved identity is not authority:
//! replay binds the complete declaration layout before the call may execute.
use crate::hir::{DeclarationId, DeclarationIndex, ResolvedType};
use std::fmt::Write as _;
pub(crate) const NAME: &str = "vec_sort_by";
pub(crate) const PREFIX: &str = "core.vec.sort-by.v1:";
pub(crate) const MAX_SELECTOR_BYTES: usize = 1024;
pub(crate) const MAX_DESCRIPTOR_BYTES: usize = 16_384;
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Key {
    pub(crate) field: DeclarationId,
    pub(crate) descending: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Descriptor {
    pub(crate) element: String,
    pub(crate) layout: String,
    pub(crate) keys: Vec<Key>,
}
fn decimal_digits(value: usize) -> usize {
    value.checked_ilog10().unwrap_or(0) as usize + 1
}

fn canonical_decimal(value: &str) -> Option<usize> {
    let parsed = value.parse::<usize>().ok()?;
    // usize parsing accepts a leading '+' and redundant zeroes. Either
    // spelling is longer than the minimal decimal representation.
    (value.len() == decimal_digits(parsed)).then_some(parsed)
}

pub(super) fn part_len(value: &str) -> Option<usize> {
    let length = value.len();
    length.checked_add(decimal_digits(length))?.checked_add(1)
}
pub(super) fn part(out: &mut String, value: &str) {
    write!(out, "{}:{value}", value.len()).unwrap();
}
const MAX_KEYS: usize = 8;

/// Borrow selector names or wire IDs until the whole ordered list is valid.
/// Only selectors require identifier syntax. Persistent IDs are arbitrary bytes
/// of UTF-8, including delimiters and NUL.
struct Selection<'a> {
    entries: [(&'a str, bool); MAX_KEYS],
    len: usize,
}

impl<'a> Selection<'a> {
    fn new() -> Self {
        Self {
            entries: [("", false); MAX_KEYS],
            len: 0,
        }
    }

    fn keys(&self) -> &[(&'a str, bool)] {
        &self.entries[..self.len]
    }

    fn push(&mut self, field: &'a str, descending: bool) -> Option<()> {
        if self.keys().iter().any(|(old, _)| *old == field) {
            return None;
        }
        *self.entries.get_mut(self.len)? = (field, descending);
        self.len += 1;
        Some(())
    }

    fn bind(&self, mut lookup: impl FnMut(&str) -> Option<DeclarationId>) -> Option<Vec<Key>> {
        let mut keys = Vec::with_capacity(self.len);
        for &(name, descending) in self.keys() {
            keys.push(Key {
                field: lookup(name)?,
                descending,
            });
        }
        Some(keys)
    }
}

fn selector(value: &str) -> Option<Selection<'_>> {
    if value.is_empty() || value.len() > MAX_SELECTOR_BYTES {
        return None;
    }
    let mut keys = Selection::new();
    for item in value.split(',') {
        let (name, direction) = item.split_once(':')?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || name.as_bytes()[0].is_ascii_digit()
        {
            return None;
        }
        let descending = match direction {
            "asc" => false,
            "desc" => true,
            _ => return None,
        };
        keys.push(name, descending)?;
    }
    Some(keys)
}
impl Descriptor {
    /// Source and HIR supply independent layout and field lookups. Bind the
    /// ordered selector and reserve the complete descriptor in the same order.
    fn from_selector(
        element: String,
        layout: String,
        value: &str,
        lookup: impl FnMut(&str) -> Option<DeclarationId>,
    ) -> Option<Self> {
        let keys = selector(value)?.bind(lookup)?;
        let descriptor = Self {
            element,
            layout,
            keys,
        };
        descriptor.reserve_identity()?;
        Some(descriptor)
    }

    /// A field operation selects exactly one ascending key. Move the
    /// authenticated identity out with its layout instead of rebuilding it.
    pub(super) fn into_ascending_field(self) -> Option<(String, String, DeclarationId)> {
        let [key]: [Key; 1] = self.keys.try_into().ok()?;
        (!key.descending).then_some((self.element, self.layout, key.field))
    }

    fn field_ids(&self) -> impl ExactSizeIterator<Item = (&str, bool)> + Clone {
        self.keys
            .iter()
            .map(|key| (key.field.as_str(), key.descending))
    }

    pub(super) fn reserve_identity(&self) -> Option<usize> {
        reserve_wire(&self.element, &self.layout, self.field_ids())
    }

    pub(crate) fn identity(&self) -> Option<String> {
        encode_wire(&self.element, &self.layout, self.field_ids())
    }
}

fn reserve_wire<'a>(
    element: &str,
    layout: &str,
    keys: impl ExactSizeIterator<Item = (&'a str, bool)>,
) -> Option<usize> {
    if !(1..=MAX_KEYS).contains(&keys.len()) {
        return None;
    }
    let mut length = PREFIX
        .len()
        .checked_add(part_len(element)?)?
        .checked_add(part_len(layout)?)?
        .checked_add(2)?;
    for (field, _) in keys {
        length = length.checked_add(part_len(field)?)?.checked_add(1)?;
    }
    if length > MAX_DESCRIPTOR_BYTES || !crate::bounded_output::reserve_active_required(length) {
        return None;
    }
    Some(length)
}

fn encode_wire<'a>(
    element: &str,
    layout: &str,
    keys: impl ExactSizeIterator<Item = (&'a str, bool)> + Clone,
) -> Option<String> {
    let length = reserve_wire(element, layout, keys.clone())?;
    let mut out = String::with_capacity(length);
    out.push_str(PREFIX);
    part(&mut out, element);
    part(&mut out, layout);
    write!(out, "{}:", keys.len()).unwrap();
    for (field, descending) in keys {
        part(&mut out, field);
        out.push(if descending { 'd' } else { 'a' });
    }
    (out.len() <= MAX_DESCRIPTOR_BYTES).then_some(out)
}

pub(super) fn take<'a>(input: &mut &'a str) -> Option<&'a str> {
    let (size, tail) = input.split_once(':')?;
    let size_value = canonical_decimal(size)?;
    let value = tail.get(..size_value)?;
    *input = tail.get(size_value..)?;
    Some(value)
}

/// The three-part encoding shared by scalar updates and field uniqueness.
/// Each operation supplies its own prefix and rederives admission separately.
#[derive(PartialEq, Eq)]
pub(super) struct FieldWire<'a> {
    pub(super) element: &'a str,
    pub(super) layout: &'a str,
    pub(super) field: &'a str,
}

impl<'a> FieldWire<'a> {
    pub(super) fn decode(prefix: &str, identity: &'a str) -> Option<Self> {
        if identity.len() > MAX_DESCRIPTOR_BYTES {
            return None;
        }
        let mut input = identity.strip_prefix(prefix)?;
        let result = Self {
            element: take(&mut input)?,
            layout: take(&mut input)?,
            field: take(&mut input)?,
        };
        // Preserve the original canonical re-encoding charge, even on a
        // subsequent stale layout or missing field.
        (input.is_empty() && crate::bounded_output::reserve_active_required(identity.len()))
            .then_some(result)
    }

    pub(super) fn reserve(&self, prefix: &str) -> Option<usize> {
        let length = prefix
            .len()
            .checked_add(part_len(self.element)?)?
            .checked_add(part_len(self.layout)?)?
            .checked_add(part_len(self.field)?)?;
        (length <= MAX_DESCRIPTOR_BYTES && crate::bounded_output::reserve_active_required(length))
            .then_some(length)
    }

    pub(super) fn encode(&self, prefix: &str) -> Option<String> {
        let length = self.reserve(prefix)?;
        let mut out = String::with_capacity(length);
        out.push_str(prefix);
        part(&mut out, self.element);
        part(&mut out, self.layout);
        part(&mut out, self.field);
        (out.len() == length).then_some(out)
    }

    pub(super) fn lookup<'i>(
        &self,
        index: &'i DeclarationIndex,
        element: &ResolvedType,
    ) -> Option<(usize, &'i str, &'i ResolvedType)> {
        let ResolvedType::Nominal { declaration, .. } = element else {
            return None;
        };
        let (position, field) = index
            .record_fields(declaration)?
            .iter()
            .enumerate()
            .find(|(_, field)| field.id.as_str() == self.field)?;
        Some((position, &index.declaration(&field.id)?.name, &field.ty))
    }
}

struct SortWire<'a> {
    element: &'a str,
    layout: &'a str,
    selection: Selection<'a>,
}

impl<'a> SortWire<'a> {
    fn decode(identity: &'a str) -> Option<Self> {
        if identity.len() > MAX_DESCRIPTOR_BYTES {
            return None;
        }
        let mut input = identity.strip_prefix(PREFIX)?;
        let element = take(&mut input)?;
        let layout = take(&mut input)?;
        let (count, mut tail) = input.split_once(':')?;
        let n = canonical_decimal(count)?;
        if !(1..=MAX_KEYS).contains(&n) {
            return None;
        }
        let mut selection = Selection::new();
        for _ in 0..n {
            let field = take(&mut tail)?;
            let descending = match tail.as_bytes().first()? {
                b'a' => false,
                b'd' => true,
                _ => return None,
            };
            tail = tail.get(1..)?;
            selection.push(field, descending)?;
        }
        // Keep the canonical re-encoding charge before consulting the index.
        (tail.is_empty() && crate::bounded_output::reserve_active_required(identity.len()))
            .then_some(Self {
                element,
                layout,
                selection,
            })
    }

    fn matches(&self, expected: &Descriptor) -> bool {
        self.element == expected.element
            && self.layout == expected.layout
            && self.selection.keys().iter().copied().eq(expected
                .keys
                .iter()
                .map(|key| (key.field.as_str(), key.descending)))
    }
}

/// The field identities that an operation with literal keys binds, in the
/// order of its keys.
pub(crate) fn bound_fields(identity: &str) -> Option<Vec<&str>> {
    for prefix in [super::field_unique::PREFIX, super::field_update::PREFIX] {
        if identity.starts_with(prefix) {
            return Some(vec![FieldWire::decode(prefix, identity)?.field]);
        }
    }
    let wire = SortWire::decode(identity)?;
    Some(wire.selection.keys().iter().map(|key| key.0).collect())
}

#[cfg(test)]
pub(crate) fn decode(identity: &str) -> Option<Descriptor> {
    let wire = SortWire::decode(identity)?;
    Some(Descriptor {
        element: wire.element.to_owned(),
        layout: wire.layout.to_owned(),
        keys: wire
            .selection
            .bind(|field| Some(DeclarationId::new(field)))?,
    })
}
fn field_identity_key(ty: &ResolvedType) -> Option<&'static str> {
    Some(match ty {
        ResolvedType::I64 => "i64",
        ResolvedType::I32 => "i32",
        ResolvedType::U8 => "u8",
        ResolvedType::Usize => "usize",
        ResolvedType::Char => "char",
        ResolvedType::F32 => "f32",
        ResolvedType::F64 => "f64",
        ResolvedType::Bool => "bool",
        ResolvedType::String => "string",
        ResolvedType::Bytes => "bytes",
        _ => return None,
    })
}

fn layout_key<'a>(
    element: &str,
    fields: impl Iterator<Item = Option<(&'a str, &'static str)>> + Clone,
    family: &str,
    capacity: u64,
) -> Option<String> {
    let mut length = part_len(family)?
        .checked_add(part_len(element)?)?
        .checked_add(21)?;
    for field in fields.clone() {
        let (id, ty) = field?;
        length = length
            .checked_add(part_len(id)?)?
            .checked_add(part_len(ty)?)?;
    }
    if length > MAX_DESCRIPTOR_BYTES || !crate::bounded_output::reserve_active_required(length) {
        return None;
    }
    let mut out = String::with_capacity(length);
    part(&mut out, family);
    part(&mut out, element);
    write!(out, "{capacity}:").unwrap();
    for field in fields {
        let (id, ty) = field?;
        part(&mut out, id);
        part(&mut out, ty);
    }
    Some(out)
}
pub(crate) fn resolve(
    index: &DeclarationIndex,
    element: &ResolvedType,
    value: &str,
) -> Option<Descriptor> {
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
    let copy = crate::hir::copy_record_collection::admitted(index, element);
    // A vector in a field has no key, and none is a key.
    let owned = crate::hir::owned_leaf_collection::layout(index, element)
        .filter(|layout| !layout.holds_rows());
    if !copy && owned.is_none() {
        return None;
    }
    let fields = index.record_fields(declaration)?;
    if declaration.as_str().len() > MAX_DESCRIPTOR_BYTES
        || fields
            .iter()
            .any(|f| f.id.as_str().len() > MAX_DESCRIPTOR_BYTES)
    {
        return None;
    }
    if fields.iter().any(|field| {
        index
            .declaration(&field.id)
            .is_none_or(|d| d.identity_origin != crate::hir::IdentityOrigin::Explicit)
    }) {
        return None;
    }
    let capacity = if copy {
        crate::vec_ops::MAX_CAPACITY / fields.len() as u64
    } else {
        owned?.contract_capacity()
    };
    let element = element.identity_key();
    let layout = layout_key(
        &element,
        fields
            .iter()
            .map(|f| Some((f.id.as_str(), field_identity_key(&f.ty)?))),
        if copy { "copy-record" } else { "owned-record" },
        capacity,
    )?;
    Descriptor::from_selector(element, layout, value, |name| {
        fields
            .iter()
            .find(|f| index.declaration(&f.id).is_some_and(|d| d.name == name))
            .map(|field| field.id.clone())
    })
}
pub(crate) fn replay(
    index: &DeclarationIndex,
    element: &ResolvedType,
    identity: &str,
) -> Option<Descriptor> {
    let wire = SortWire::decode(identity)?;
    let ResolvedType::Nominal { declaration, .. } = element else {
        return None;
    };
    let fields = index.record_fields(declaration)?;
    let mut literal = String::new();
    for &(id, descending) in wire.selection.keys() {
        let field = fields.iter().find(|f| f.id.as_str() == id)?;
        if !literal.is_empty() {
            literal.push(',');
        }
        let name = &index.declaration(&field.id)?.name;
        write!(
            literal,
            "{name}:{}",
            if descending { "desc" } else { "asc" }
        )
        .unwrap();
    }
    let mut expected = resolve(index, element, &literal)?;
    if !wire.matches(&expected) {
        return None;
    }
    // Preserve the original exact-length result buffers.
    expected.element.shrink_to_fit();
    expected.layout.shrink_to_fit();
    Some(expected)
}
pub(crate) fn positions(
    index: &DeclarationIndex,
    element: &ResolvedType,
    identity: &str,
) -> Option<Vec<(usize, bool)>> {
    let descriptor = replay(index, element, identity)?;
    let ResolvedType::Nominal { declaration, .. } = element else {
        return None;
    };
    let fields = index.record_fields(declaration)?;
    descriptor
        .keys
        .iter()
        .map(|key| {
            Some((
                fields.iter().position(|f| f.id == key.field)?,
                key.descending,
            ))
        })
        .collect()
}

/// Independent source layout derivation; no resolved or generated facts enter.
fn source_layout(
    declaration: &crate::ast::TypeDeclaration,
) -> Option<(String, String, &[crate::ast::FieldDeclaration])> {
    use crate::ast::{Type, TypeDeclarationKind};
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    if !declaration.explicit_id
        || !declaration.type_parameters.is_empty()
        || !(1..=8).contains(&fields.len())
        || fields.iter().any(|f| !f.explicit_id)
    {
        return None;
    }
    let copy = crate::source_verify::copy_record_declaration_admitted(declaration);
    if !copy && !crate::source_verify::owned_leaf_declaration_admitted(declaration, &|_| false) {
        return None;
    }
    if declaration.stable_id.len() > MAX_DESCRIPTOR_BYTES
        || fields
            .iter()
            .any(|f| f.stable_id.len() > MAX_DESCRIPTOR_BYTES)
    {
        return None;
    }
    let field_keys = fields.iter().map(|field| {
        let ty = match field.ty {
            Type::I64 => ResolvedType::I64,
            Type::I32 => ResolvedType::I32,
            Type::U8 => ResolvedType::U8,
            Type::Usize => ResolvedType::Usize,
            Type::Bool => ResolvedType::Bool,
            Type::Char => ResolvedType::Char,
            Type::F32 => ResolvedType::F32,
            Type::F64 => ResolvedType::F64,
            Type::String => ResolvedType::String,
            Type::Bytes => ResolvedType::Bytes,
            _ => return None,
        };
        Some((field.stable_id.as_str(), field_identity_key(&ty)?))
    });
    let capacity = if copy {
        crate::vec_ops::MAX_CAPACITY / fields.len() as u64
    } else {
        let owned = fields
            .iter()
            .filter(|field| matches!(field.ty, Type::String | Type::Bytes))
            .count() as u64;
        let scalar = fields.len() as u64 - owned;
        let scalar = crate::vec_ops::MAX_CAPACITY
            .checked_div(scalar)
            .unwrap_or(crate::vec_ops::MAX_CAPACITY);
        scalar
            .min(
                crate::vec_ops::MAX_OWNED_PAYLOAD_BYTES
                    / (owned * crate::vec_ops::OWNED_PAYLOAD_BYTES_PER_ELEMENT),
            )
            .min(crate::vec_ops::MAX_CAPACITY)
    };
    let element = ResolvedType::nominal_identity_key(&declaration.stable_id);
    let layout = layout_key(
        &element,
        field_keys,
        if copy { "copy-record" } else { "owned-record" },
        capacity,
    )?;
    Some((element, layout, fields))
}

fn source_field<'a>(fields: &'a [crate::ast::FieldDeclaration], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.stable_id.as_str())
}

#[cfg(test)]
pub(crate) fn source(declaration: &crate::ast::TypeDeclaration, value: &str) -> Option<Descriptor> {
    let (element, layout, fields) = source_layout(declaration)?;
    Descriptor::from_selector(element, layout, value, |name| {
        Some(DeclarationId::new_unfunded_borrowed(source_field(
            fields, name,
        )?))
    })
}

/// Authenticate the same one-key ascending selector as the owned sort
/// descriptor. Only the layout strings need backing during the callback.
pub(super) fn with_source_field<T>(
    declaration: &crate::ast::TypeDeclaration,
    value: String,
    use_field: impl FnOnce(FieldWire<'_>) -> Option<T>,
) -> Option<T> {
    let (element, layout, fields) = source_layout(declaration)?;
    let selection = selector(&value)?;
    let &[(name, false)] = selection.keys() else {
        return None;
    };
    let field = source_field(fields, name)?;
    reserve_wire(&element, &layout, std::iter::once((field, false)))?;
    // The formatted selector was temporary in the owned path too.
    drop(value);
    use_field(FieldWire {
        element: &element,
        layout: &layout,
        field,
    })
}

/// When only the wire escapes, reuse the bounded selector slots for borrowed
/// IDs. Duplicate checks apply to names before binding, never to the resulting
/// spellings. Keep both the descriptor and output reservations in that order.
pub(crate) fn source_identity(
    declaration: &crate::ast::TypeDeclaration,
    value: &str,
) -> Option<String> {
    let (element, layout, fields) = source_layout(declaration)?;
    let mut selected = selector(value)?;
    for (name, _) in &mut selected.entries[..selected.len] {
        *name = source_field(fields, name)?;
    }
    let keys = selected.keys().iter().copied();
    reserve_wire(&element, &layout, keys.clone())?;
    encode_wire(&element, &layout, keys)
}

pub(crate) fn expression_positions(
    index: &DeclarationIndex,
    expression: &crate::hir::ResolvedExpr,
) -> Option<Vec<(usize, bool)>> {
    let crate::hir::ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &expression.kind
    else {
        return None;
    };
    let [element] = type_arguments.as_slice() else {
        return None;
    };
    if args.len() != 1
        || args[0].ty != crate::vec_ops::resolved_vec(element.clone())
        || args[0].ownership != crate::hir::OwnershipMode::Own
        || expression.ty != args[0].ty
        || expression.ownership != crate::hir::OwnershipMode::Own
    {
        return None;
    }
    positions(index, element, callee.as_str())
}

pub(crate) fn uses(program: &crate::hir::ResolvedProgram) -> bool {
    super::uses_descriptor(program, PREFIX)
}

#[cfg(test)]
mod source_identity_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod source_field_tests;
