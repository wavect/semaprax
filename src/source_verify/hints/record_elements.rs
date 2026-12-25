//! Why a record cannot be a `Vec` element here, or how to read one that is.
use super::super::declared_type::copy_record_collection::source_admitted;
use super::super::declared_type::owned_leaf_collection::{is_vector, program_admitted};
use super::super::declared_type::sealed_outcome;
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
    // A recursive variant that a vector stores is refused for the operation.
    let stored =
        crate::source_verify::declared_type::copy_record_collection::variant_declaration_admitted(
            declaration,
        );
    if !stored && crate::recursive_variants::ast_program_is_recursive(program, element?) {
        return Some(super::recursive::element(name));
    }
    if let TypeDeclarationKind::Variant { cases } = &declaration.kind {
        // `Vec<Bush>` in a case of `Bush` is a tree with many children.
        let mut fields = cases.iter().flat_map(|case| &case.fields);
        if !stored && fields.any(|field| super::recursive::names(&field.ty, name)) {
            return Some(super::recursive::element(name));
        }
        if !crate::hir::copy_record_collection::VARIANT_ROWS {
            return Some(format!(
                "a vector does not store the variant `{name}`: store a record with a number for \
                 the case and the values of the cases, `record {name}Row {{ kind: i64, size: i64 }}`, \
                 and choose with `match row.kind {{ 0 => …, _ => … }}`"
            ));
        }
        // A variant that a vector stores is refused for the operation.
        if crate::source_verify::declared_type::copy_record_collection::variant_declaration_admitted(
            declaration,
        ) {
            return Some(format!(
                "a vector of the variant `{name}` is made, grown, read and written, as in \
                 `v.push(x)`, `v[i]`, `v[i] = x` and `for x in v`; a variant has no order and no \
                 field, so it is not sorted, made unique or updated in one field: build the \
                 other vector in a loop with `match v[i] {{ … }}`"
            ));
        }
        return Some(format!(
            "a vector stores a variant whose cases carry only Copy scalars, at most 7 values \
             over all cases; `{name}` is outside that shape: store a record with a number for \
             the case and the values of the cases, `record {name}Row {{ kind: i64, size: i64 }}`, \
             and choose with `match row.kind {{ 0 => …, _ => … }}`"
        ));
    }
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    // `kids: Vec<Node>` in `record Node`: no identity or field count helps.
    if fields
        .iter()
        .any(|field| super::recursive::names(&field.ty, name))
    {
        return Some(super::recursive::record_element(name));
    }
    if let Some(help) = sealed_outcome::element_help(name, fields) {
        return Some(help);
    }
    Some(if !declaration.explicit_id {
        format!(
            "a vector stores only records with their own identity: add \
             `@id(\"your.namespace.{}\")` before `record {name}`; its fields need none",
            name.to_ascii_lowercase()
        )
    } else if program_admitted(program, declaration) {
        let (vectors, read): (Vec<_>, Vec<_>) =
            fields.iter().partition(|field| is_vector(&field.ty));
        let names = |fields: &[&crate::ast::FieldDeclaration]| {
            let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
            names.join(", ")
        };
        let Some(vector) = vectors.first().map(|field| field.name.as_str()) else {
            let first = read.first().map_or("field", |field| field.name.as_str());
            return Some(format!(
                "a row that owns a text or bytes is read in place: `items[index].{first}`, or \
                 `for borrow item in items {{ ... item.{first} ... }}`; `{name}` has the fields \
                 {}; `vec_clone_at<{name}>(items, index)` copies the whole record",
                names(&read)
            ));
        };
        let in_place = read.first().map_or(String::new(), |field| {
            format!(
                "; `items[index].{}` reads one of {} in place",
                field.name,
                names(&read)
            )
        });
        format!(
            "copy a row that owns a vector: `let item = vec_clone_at<{name}>(items, index);`, \
             then read `item.{vector}`{in_place}; such rows are not sorted, and \
             `vec_replace<{name}>(items, index, item)` changes one"
        )
    } else if fields
        .iter()
        .any(|field| flat_rows(program, &field.ty) && (1..=8).contains(&fields.len()))
        && fields
            .iter()
            .all(|field| !is_vector(&field.ty) || flat_rows(program, &field.ty))
        && fields.iter().any(|field| !field.explicit_id)
    {
        format!(
            "a record that owns a vector needs an `@id` on each of its fields: write \
             `record {name} {{ @id(\"your.namespace.{}.{}\") {}: …, … }}`",
            name.to_ascii_lowercase(),
            fields[0].name,
            fields[0].name
        )
    } else {
        format!(
            "a vector stores a record of 1 to 8 fields that are each a Copy scalar, \
             `string` or `Bytes`, or a `Vec` of a Copy scalar or of a \
             record of Copy scalars; `{name}` is outside that shape{}",
            rows_beside(program, name, fields)
        )
    })
}

/// Whether `ty` is a vector that a stored record may own: of a Copy scalar, or of
/// a record of them.
pub(super) fn flat_rows(program: &dyn ProgramSource, ty: &Type) -> bool {
    crate::vec_ops::ast_copy_vec(ty)
        || crate::hir::owned_leaf_collection::RECORD_ROWS
            && matches!(ty, Type::Named { name, arguments } if name == "Vec"
                && matches!(arguments.as_slice(), [row] if source_admitted(program, row)))
}

/// The form for a record that holds a vector of texts, records or vectors: the
/// rows of all of them in one vector, each with the position of its owner.
fn rows_beside(
    program: &dyn ProgramSource,
    name: &str,
    fields: &[crate::ast::FieldDeclaration],
) -> String {
    let held = fields.iter().find_map(|field| match &field.ty {
        Type::Named { name, arguments } if name == "Vec" => match arguments.as_slice() {
            [row] if !flat_rows(program, &field.ty) => Some((field, row)),
            _ => None,
        },
        _ => None,
    });
    let Some((field, row)) = held else {
        return String::new();
    };
    let owner = name.to_ascii_lowercase();
    let form = match row {
        Type::Named { name, arguments } if arguments.is_empty() => format!(
            "`{owner}: usize` in `record {name}` and one `let mut {}: Vec<{name}> = [];`",
            field.name
        ),
        _ => format!(
            "`record {name}Row {{ {owner}: usize, value: {row} }}` and one `let mut {}: \
             Vec<{name}Row> = [];`",
            field.name
        ),
    };
    format!(
        ", as `{}` holds more than scalars. Keep the rows of every `{name}` in one vector, each \
         with the position of its `{name}`: {form}",
        field.name
    )
}
