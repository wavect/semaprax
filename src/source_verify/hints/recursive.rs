//! What a refused recursive type or use may be instead
//! (`docs/RECURSIVE-VARIANTS-V1.md`).
use super::super::type_table::TypeTable;
use crate::ast::{Type, TypeDeclaration, TypeDeclarationKind};
use std::collections::BTreeSet;

pub(in crate::source_verify) const RECORD: &str = "a record holds its fields by value, so it cannot hold itself: declare a variant, whose case fields may name the variant again and whose empty case ends the data, as in `variant Tree { Leaf, Node { left: Tree, key: i64, right: Tree } }`";

/// Whether a field of the record `name` spells the record again, such as
/// `Option<Node>` or `Vec<Node>` in `record Node`.
pub(in crate::source_verify) fn record_spells_itself(types: &TypeTable<'_>, name: &str) -> bool {
    matches!(types.declaration(name).map(|item| &item.kind),
        Some(TypeDeclarationKind::Record { fields })
            if fields.iter().any(|field| names(&field.ty, name)))
}

pub(super) fn names(ty: &Type, name: &str) -> bool {
    match ty {
        Type::Named {
            name: other,
            arguments,
        } => other == name || arguments.iter().any(|argument| names(argument, name)),
        _ => false,
    }
}

/// Whether the fields of this record reach the declaration by value.
fn record_reaches(types: &TypeTable<'_>, record: &str, name: &str) -> bool {
    let mut pending = vec![record];
    let mut seen = BTreeSet::new();
    while let Some(next) = pending.pop() {
        if next == name {
            return true;
        }
        let Some(item) = types.declaration(next).filter(|_| seen.insert(next)) else {
            continue;
        };
        let fields: Vec<_> = match &item.kind {
            TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. } => {
                fields.iter().collect()
            }
            TypeDeclarationKind::Variant { cases } => {
                cases.iter().flat_map(|case| &case.fields).collect()
            }
            TypeDeclarationKind::Resource { .. } => continue,
        };
        pending.extend(fields.into_iter().filter_map(|field| match &field.ty {
            Type::Named { name, .. } => Some(name.as_str()),
            _ => None,
        }));
    }
    false
}

/// The help for a refused case field that makes the variant recursive.
pub(in crate::source_verify) fn case_field(
    types: &TypeTable<'_>,
    owner: &TypeDeclaration,
    field: &Type,
) -> Option<String> {
    let Type::Named { name, arguments } = field else {
        return None;
    };
    let owned = &owner.name;
    if name == "Self" && arguments.is_empty() && types.declaration(name).is_none() {
        return Some(format!(
            "write `{owned}`: a case field that names its variant refers to an immutable node"
        ));
    }
    let itself = Type::Named {
        name: owned.clone(),
        arguments: Vec::new(),
    };
    if types.is_recursive_variant(field) && !types.is_recursive_variant(&itself) {
        return Some(format!(
            "`{owned}` is not recursive itself, so it owns its other data and holds no node beside it: put a text in a case of `{name}`, whose nodes may hold a `string`"
        ));
    }
    if types.is_recursive_variant(field) {
        return Some(format!(
            "every case field of a recursive variant is a Copy scalar, a `string`, a record of Copy scalars or a recursive variant, and `{name}` holds other data: write the fields of a record directly in the case, and keep other data in one vector and its index in the node, `row: usize`"
        ));
    }
    if !owner.type_parameters.is_empty() {
        return names(field, owned).then(|| {
            format!(
                "a recursive variant has no type parameters: declare one variant for each type of its values, and write the field as `next: {owned}`"
            )
        });
    }
    if !arguments.is_empty() {
        return names(field, owned).then(|| {
            format!(
                "name the variant itself, `next: {owned}`: the field refers to an immutable node, and a case without fields ends the data; for many children declare `variant {owned}List {{ End, Item {{ first: {owned}, rest: {owned}List }} }}` and write `children: {owned}List`"
            )
        });
    }
    if !matches!(
        types.declaration(name).map(|item| &item.kind),
        Some(TypeDeclarationKind::Record { .. } | TypeDeclarationKind::Class { .. })
    ) {
        return None;
    }
    if record_reaches(types, name, owned) {
        return Some(format!(
            "only case fields refer to the variant again: write the fields of the record `{name}` directly in the case of `{owned}`"
        ));
    }
    types.is_recursive_variant(&itself).then(|| {
        format!(
            "a node holds a record of Copy scalars only: write the fields of a record directly in the case of `{owned}`, where a field may be a `string`"
        )
    })
}

/// The help for `==` on a recursive variant.
pub(in crate::source_verify) fn equality(name: &str) -> String {
    format!(
        "two values of the recursive variant `{name}` are compared by a function of your own: `match` both, compare the scalars, and call the function for the fields that name `{name}`"
    )
}

/// The help for a vector of a recursive variant.
pub(in crate::source_verify) fn element(name: &str) -> String {
    format!(
        "a recursive variant holds no vector, and a vector stores one only where its cases carry Copy scalars and nodes of the variant itself, at most 7 values over all cases: chain the values with `variant {name}List {{ End, Item {{ first: {name}, rest: {name}List }} }}`, or keep the scalars of one node in a record and store the index of the next one"
    )
}

/// The help for a vector of the record `name` in a field of that record.
pub(super) fn record_element(name: &str) -> String {
    format!(
        "a record holds no vector of itself: declare two variants, `variant {name} {{ End, Item {{ value: i64, kids: {name}List }} }}` and `variant {name}List {{ End, Item {{ first: {name}, rest: {name}List }} }}`, or keep all rows in one vector and in each row the index of its parent, `parent: i64`"
    )
}

/// The help for a recursive variant as the type argument of a function.
pub(in crate::source_verify) fn type_argument(
    types: &TypeTable<'_>,
    function: &str,
    arguments: &[Type],
) -> Option<String> {
    arguments.iter().find_map(|argument| match argument {
        Type::Named { name, .. } if types.is_recursive_variant(argument) => Some(format!(
            "a type parameter stands for no recursive variant: write a function like `{function}` for `{name}`"
        )),
        _ => None,
    })
}
