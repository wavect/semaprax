//! `Some(x)`, `None`, `Ok(v)` and `Err(e)` where a parameter, a record field or
//! the variable of an assignment declares the type
//! (`docs/PRELUDE-SHORTHAND-V1.md`):
//!
//! ```text
//! find(Some(4))                    find(Option<i64>::Some { value: 4 })
//! User { age: 3, nick: None }      User { age: 3, nick: Option<i64>::None {} }
//! best = Some(n);                  best = Option<i64>::Some { value: n };
//! ```
//!
//! A name in scope and a function of the file keep their own meaning.

use crate::ast::{Expr, ExprKind, Program, Type, TypeDeclarationKind};

use super::{text_copies::StoredFields, Pass};

fn outcome(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if !arguments.is_empty() && matches!(name.as_str(), "Option" | "Result"))
}

/// The `Option` and `Result` fields of each record and class without type
/// parameters, by name.
pub(super) fn outcome_fields(program: &Program) -> StoredFields {
    let mut known = StoredFields::new();
    for declaration in &program.types {
        let (TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. }) =
            &declaration.kind
        else {
            continue;
        };
        if !declaration.type_parameters.is_empty() {
            continue;
        }
        let held = fields.iter().filter(|field| outcome(&field.ty));
        let held = held.map(|field| (field.name.clone(), field.ty.clone()));
        known.insert(declaration.name.clone(), held.collect());
    }
    known
}

impl Pass<'_> {
    pub(super) fn outcome_field(&self, ty: &str, field: &str) -> Option<Type> {
        let mut fields = self.outcomes.get(ty)?.iter();
        fields
            .find(|(name, _)| name == field)
            .map(|(_, ty)| ty.clone())
    }

    pub(super) fn short_outcome(&self, value: &mut Expr, expected: Option<&Type>) {
        let Some(expected) = expected.filter(|ty| outcome(ty)) else {
            return;
        };
        let Type::Named { name, arguments } = expected else {
            return;
        };
        if let ExprKind::Call { name: word, .. } | ExprKind::Var(word) = &value.kind {
            if self.scope.get(word).is_some() || self.functions.contains_key(word) {
                return;
            }
            self.parser.expand_short_constructor(value, name);
        }
        if let ExprKind::ConstructVariant {
            type_name,
            type_arguments,
            ..
        } = &mut value.kind
        {
            if type_name == name && type_arguments.is_empty() {
                type_arguments.clone_from(arguments);
            }
        }
    }
}
