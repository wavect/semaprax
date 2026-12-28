//! The identities of the records in a file that writes none
//! (`docs/LIST-SYNTAX-V1.md`, records without `@id`).
//!
//! ```text
//! record City { name: string }     @id("app.City") record City {
//! let v: Vec<City> = […];              @id("app.City.name") name: string,
//!                                  }
//! ```
//!
//! A vector keeps rows by the identity of their record, so a `Vec` of a record
//! without one was refused, and so was a record that holds a `Vec`. `fmt` prints
//! the identities, and from then on a rename keeps them. A file that writes an
//! `@id` on any type, field or case says itself what has one: there a missing
//! identity stays a refusal that names it, but for one record: with an `@id` of
//! its own and none on any field, `@id("geo.city") record City { name: string }`,
//! its fields are `geo.city.name`. Only a call that names a field of its rows
//! needs those, `vec_sort_by` or `vec_update_field`, and no such program was
//! accepted; without one the record is left as written, since a list of it was.

use std::collections::BTreeSet;

use crate::ast::{
    Expr, ExprKind, Function, Program, Statement, Type, TypeDeclaration, TypeDeclarationKind,
};

/// The plain names that a `Vec` in `ty` holds.
fn rows(ty: &Type, found: &mut BTreeSet<String>) {
    match ty {
        Type::Named { name, arguments } => {
            for argument in arguments {
                match argument {
                    Type::Named {
                        name: row,
                        arguments,
                    } if name == "Vec" && arguments.is_empty() => {
                        found.insert(row.clone());
                    }
                    _ => rows(argument, found),
                }
            }
        }
        Type::Function { parameters, result } => {
            for parameter in parameters {
                rows(parameter, found);
            }
            rows(result, found);
        }
        _ => {}
    }
}

fn holds_vec(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, .. } if name == "Vec")
}

/// The records that hold a `Vec`, themselves or in a record that they hold.
fn holders(program: &Program) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    loop {
        let before = found.len();
        for ty in &program.types {
            let TypeDeclarationKind::Record { fields } = &ty.kind else {
                continue;
            };
            let holds = |ty: &Type| {
                holds_vec(ty)
                    || matches!(ty, Type::Named { name, arguments }
                        if arguments.is_empty() && found.contains(name))
            };
            if !found.contains(&ty.name) && fields.iter().any(|field| holds(&field.ty)) {
                found.insert(ty.name.clone());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

fn row(ty: &Type, found: &mut BTreeSet<String>) {
    match ty {
        Type::Named { name, arguments } if arguments.is_empty() => {
            found.insert(name.clone());
        }
        _ => rows(ty, found),
    }
}

fn body_rows(body: &Expr, found: &mut BTreeSet<String>) {
    body.visit_all_nodes(&mut |node| match &node.kind {
        ExprKind::VecConstructor { element, .. } => row(element, found),
        ExprKind::Call {
            name,
            type_arguments,
            ..
        } => {
            for argument in type_arguments {
                if crate::vec_ops::by_name(name).is_some() {
                    row(argument, found);
                } else {
                    rows(argument, found);
                }
            }
        }
        ExprKind::Block { statements, .. } => {
            for statement in statements {
                if let Statement::Let {
                    declared: Some(ty), ..
                } = statement
                {
                    rows(ty, found);
                }
            }
        }
        _ => {}
    });
}

fn function_rows(function: &Function, found: &mut BTreeSet<String>) {
    for param in &function.params {
        rows(&param.ty, found);
    }
    rows(&function.return_type, found);
    body_rows(&function.body, found);
}

/// Whether the source writes an identity on `kind`, the parts of a type. The
/// records that tuples mean are the parser's own.
fn writes_part(kind: &TypeDeclarationKind) -> bool {
    match kind {
        TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. } => {
            fields.iter().any(|field| field.explicit_id)
        }
        TypeDeclarationKind::Variant { cases } => cases
            .iter()
            .any(|case| case.explicit_id || case.fields.iter().any(|field| field.explicit_id)),
        _ => false,
    }
}

/// The records whose rows `vec_sort_by` or `vec_update_field` reads by a field.
fn keyed_rows(program: &Program) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let methods = program.types.iter().flat_map(|ty| match &ty.kind {
        TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
        _ => &[],
    });
    for function in program.functions.iter().chain(methods) {
        function.body.visit_all_nodes(&mut |node| {
            if let ExprKind::Call {
                name,
                type_arguments,
                ..
            } = &node.kind
            {
                if matches!(name.as_str(), "vec_sort_by" | "vec_update_field") {
                    for argument in type_arguments {
                        row(argument, &mut found);
                    }
                }
            }
        });
    }
    found
}

/// Every identity that the source writes on a function, a type or a part of one.
fn written_identities(program: &Program) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut note = |explicit: bool, id: &String| {
        if explicit {
            ids.insert(id.clone());
        }
    };
    for function in &program.functions {
        note(function.explicit_id, &function.stable_id);
    }
    for ty in &program.types {
        note(ty.explicit_id, &ty.stable_id);
        match &ty.kind {
            TypeDeclarationKind::Record { fields } => {
                for field in fields {
                    note(field.explicit_id, &field.stable_id);
                }
            }
            TypeDeclarationKind::Class {
                fields, methods, ..
            } => {
                for field in fields {
                    note(field.explicit_id, &field.stable_id);
                }
                for method in methods {
                    note(method.explicit_id, &method.stable_id);
                }
            }
            TypeDeclarationKind::Variant { cases } => {
                for case in cases {
                    note(case.explicit_id, &case.stable_id);
                    for field in &case.fields {
                        note(field.explicit_id, &field.stable_id);
                    }
                }
            }
            _ => {}
        }
    }
    ids
}

/// The fields of a record that has an `@id` while none of them has.
fn write_fields(program: &mut Program) {
    let bare = |ty: &TypeDeclaration| {
        ty.explicit_id
            && ty.type_parameters.is_empty()
            && !super::tuples::is_name(&ty.name)
            && matches!(&ty.kind, TypeDeclarationKind::Record { fields }
                if !fields.is_empty() && !writes_part(&ty.kind))
    };
    if !program.types.iter().any(bare) {
        return;
    }
    let keyed = keyed_rows(program);
    let taken = written_identities(program);
    for ty in &mut program.types {
        if !bare(ty) || !keyed.contains(&ty.name) {
            continue;
        }
        let TypeDeclarationKind::Record { fields } = &mut ty.kind else {
            continue;
        };
        let part = |field: &str| format!("{}.{field}", ty.stable_id);
        if fields
            .iter()
            .any(|field| taken.contains(&part(&field.name)))
        {
            continue;
        }
        for field in fields {
            field.stable_id = part(&field.name);
            field.explicit_id = true;
        }
    }
}

/// Whether the parser put this type in the file, with its identities.
fn provided(ty: &TypeDeclaration) -> bool {
    super::tuples::is_name(&ty.name) || super::inferred::record_outcomes::provided(ty)
}

pub(super) fn write(program: &mut Program) {
    write_fields(program);
    let written = program
        .types
        .iter()
        .any(|ty| !provided(ty) && (ty.explicit_id || writes_part(&ty.kind)));
    if written || program.types.iter().all(|ty| ty.explicit_id) {
        return;
    }
    let mut found = BTreeSet::new();
    for function in &program.functions {
        function_rows(function, &mut found);
    }
    let holders = holders(program);
    for ty in &program.types {
        match &ty.kind {
            TypeDeclarationKind::Record { fields } => {
                for field in fields {
                    rows(&field.ty, &mut found);
                }
            }
            TypeDeclarationKind::Class {
                fields, methods, ..
            } => {
                for field in fields {
                    rows(&field.ty, &mut found);
                }
                for method in methods {
                    function_rows(method, &mut found);
                }
            }
            _ => {}
        }
    }
    found.extend(holders);
    let taken: BTreeSet<String> = program
        .functions
        .iter()
        .filter(|function| function.explicit_id)
        .map(|function| function.stable_id.clone())
        .collect();
    let module = &program.module;
    for ty in &mut program.types {
        let TypeDeclarationKind::Record { fields } = &mut ty.kind else {
            continue;
        };
        let vector_template = matches!(ty.type_parameters.as_slice(), [parameter]
            if fields.iter().any(|field| matches!(&field.ty, Type::Named { name, arguments }
                if name == "Vec" && matches!(arguments.as_slice(), [Type::Named { name, arguments }]
                    if name == &parameter.name && arguments.is_empty()))));
        if ty.explicit_id
            || (!ty.type_parameters.is_empty() && !vector_template)
            || !found.contains(&ty.name)
        {
            continue;
        }
        let id = format!("{module}.{}", ty.name);
        let parts: Vec<String> = fields
            .iter()
            .map(|field| format!("{id}.{}", field.name))
            .collect();
        if parts.iter().chain([&id]).any(|id| taken.contains(id)) {
            continue;
        }
        for (field, id) in fields.iter_mut().zip(parts) {
            field.stable_id = id;
            field.explicit_id = true;
        }
        ty.stable_id = id;
        ty.explicit_id = true;
    }
}
