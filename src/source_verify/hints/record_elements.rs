//! Why a record cannot be a `Vec` element here, or how to read one that is.
use super::super::declared_type::owned_leaf_collection::declaration_admitted;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Type, TypeDeclarationKind};

/// The help for a refused `Vec` of `element`, when it names a record of this
/// program: the missing record identity, the field limits, or the operations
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
    if !arguments.is_empty()
        || !declaration.type_parameters.is_empty()
        || !matches!(declaration.kind, TypeDeclarationKind::Record { .. })
    {
        return None;
    }
    Some(if !declaration.explicit_id {
        format!(
            "a vector stores only records with their own identity: add \
             `@id(\"your.namespace.{}\")` before `record {name}`; its fields need none",
            name.to_ascii_lowercase()
        )
    } else if declaration_admitted(declaration) {
        format!(
            "read the fields in place with `for borrow item in items {{ ... item.field ... }}` or \
             `vec_field<{name}>(items, index, \"field\")`; `vec_clone_at<{name}>(items, index)` \
             copies the whole record"
        )
    } else {
        format!(
            "a vector stores a record of 1 to 8 fields that are Copy scalars or `string` or \
             `Bytes`, at most two of them `string` or `Bytes`; `{name}` is outside that shape"
        )
    })
}
