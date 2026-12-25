//! Why a record cannot be a `Vec` element here, or how to read one that is.
use super::super::declared_type::owned_leaf_collection::declaration_admitted;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Type, TypeDeclarationKind};

/// The help for a refused `Vec` of `element`, when it names a variant of this
/// program, which no vector stores, or a record of it: the missing record identity, the field limits, or the operations
/// that read an admitted record without copying it out.
pub(in crate::source_verify) fn help(
    program: &dyn ProgramSource,
    element: Option<&Type>,
) -> Option<String> {
    let Some(Type::Named { name, arguments }) = element else {
        return None;
    };
    let declaration = program
        .types()
        .iter()
        .find(|declaration| declaration.name == *name)?;
    if !arguments.is_empty() || !declaration.type_parameters.is_empty() {
        return None;
    }
    if let TypeDeclarationKind::Variant { .. } = &declaration.kind {
        return Some(format!(
            "a vector does not store the variant `{name}`: store a record with a number for \
             the case and the values of the cases, `record {name}Row {{ kind: i64, size: i64 }}`, \
             and choose with `match row.kind {{ 0 => …, _ => … }}`"
        ));
    }
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    Some(if !declaration.explicit_id {
        format!(
            "a vector stores only records with their own identity: add \
             `@id(\"your.namespace.{}\")` before `record {name}`; its fields need none",
            name.to_ascii_lowercase()
        )
    } else if declaration_admitted(declaration) {
        let first = fields.first().map_or("field", |field| field.name.as_str());
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        format!(
            "a row that owns a text or bytes is read in place: `items[index].{first}`, or \
             `for borrow item in items {{ ... item.{first} ... }}`; `{name}` has the fields {}; \
             `vec_clone_at<{name}>(items, index)` copies the whole record",
            names.join(", ")
        )
    } else {
        format!(
            "a vector stores a record of 1 to 8 fields that are Copy scalars or `string` or \
             `Bytes`, at most two of them `string` or `Bytes`; `{name}` is outside that shape"
        )
    })
}
