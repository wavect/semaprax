//! The `string` of a recursive variant (`docs/RECURSIVE-VARIANTS-V1.md`): the tree
//! holds the field as a `str`, since the node store owns the text.

use crate::ast::{Program, Type, TypeDeclaration, TypeDeclarationKind};
use std::collections::BTreeSet;

/// The type of a case field as the source spells it.
pub(super) fn spelled<'a>(program: &Program, owner: &TypeDeclaration, ty: &'a Type) -> &'a Type {
    if *ty == Type::Str && reaches_itself(program, owner) {
        &Type::String
    } else {
        ty
    }
}

fn reaches_itself(program: &Program, owner: &TypeDeclaration) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![owner];
    while let Some(TypeDeclaration { kind, .. }) = pending.pop() {
        let TypeDeclarationKind::Variant { cases } = kind else {
            continue;
        };
        for field in cases.iter().flat_map(|case| &case.fields) {
            let Type::Named { name, arguments } = &field.ty else {
                continue;
            };
            if !arguments.is_empty() {
                continue;
            }
            if *name == owner.name {
                return owner.type_parameters.is_empty();
            }
            if seen.insert(name.as_str()) {
                let mut types = program.types.iter();
                pending.extend(
                    types.find(|item| item.name == *name && item.type_parameters.is_empty()),
                );
            }
        }
    }
    false
}
