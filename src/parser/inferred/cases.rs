//! A case without payload by its name alone (`docs/PATTERN-SUGAR-V1.md`):
//!
//! ```text
//! match light { Red => 3, … }   match light { Light::Red {} => 3, … }
//! let light = Red;              let light = Light::Red {};
//! ```
//!
//! An arm is read so where the matched value certainly has the type of a
//! variant of this file; a name that binds such a value whole was refused. In
//! an expression the name must have no other meaning in scope, and one variant
//! of the file has that case; the name was an unknown value.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, ExprKind, MatchArm, MatchPattern, Program, RecordMatchFieldPattern,
    RecordMatchPatternField, Type, TypeDeclarationKind,
};

use super::Pass;

#[derive(Default)]
pub(super) struct Cases {
    /// The variants of the file without type parameters.
    variants: BTreeSet<String>,
    /// Each case without payload, with its variant.
    bare: BTreeSet<(String, String)>,
    /// The only variant with a case of this name; `None` where several have it.
    owners: BTreeMap<String, Option<String>>,
}

pub(super) fn cases(program: &Program) -> Cases {
    let mut known = Cases::default();
    for declaration in &program.types {
        let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
            continue;
        };
        let plain = declaration.type_parameters.is_empty();
        if plain {
            known.variants.insert(declaration.name.clone());
        }
        for case in cases {
            if plain && case.fields.is_empty() {
                known
                    .bare
                    .insert((declaration.name.clone(), case.name.clone()));
            }
            known
                .owners
                .entry(case.name.clone())
                .and_modify(|owner| *owner = None)
                .or_insert_with(|| Some(declaration.name.clone()));
        }
    }
    known
}

/// Every name that `pattern` binds.
pub(super) fn binders(pattern: &MatchPattern) -> Vec<&str> {
    match pattern {
        MatchPattern::Binding { name, .. } => vec![name],
        MatchPattern::Variant { fields, .. } => {
            fields.iter().map(|field| field.binding.as_str()).collect()
        }
        MatchPattern::Record { fields, .. } => {
            let mut found = Vec::new();
            let mut open: Vec<&RecordMatchPatternField> = fields.iter().collect();
            while let Some(field) = open.pop() {
                match &field.pattern {
                    RecordMatchFieldPattern::Binding { name, .. } => found.push(name.as_str()),
                    RecordMatchFieldPattern::Record { fields, .. } => open.extend(fields),
                    RecordMatchFieldPattern::Wildcard { .. } => {}
                }
            }
            found
        }
        _ => Vec::new(),
    }
}

impl Pass<'_> {
    /// The type of a constructed case of a variant of this file.
    pub(super) fn constructed_case(&self, name: &str, arguments: &[Type]) -> Option<Type> {
        (arguments.is_empty() && self.cases.variants.contains(name)).then(|| Type::Named {
            name: name.to_owned(),
            arguments: Vec::new(),
        })
    }

    pub(super) fn bare_case(&self, value: &mut Expr) {
        let ExprKind::Var(name) = &value.kind else {
            return;
        };
        if self.scope.get(name).is_some() || self.functions.contains_key(name) {
            return;
        }
        let Some(Some(owner)) = self.cases.owners.get(name) else {
            return;
        };
        if !self.cases.bare.contains(&(owner.clone(), name.clone())) {
            return;
        }
        value.kind = ExprKind::ConstructVariant {
            type_name: owner.clone(),
            type_span: value.span,
            type_arguments: Vec::new(),
            case_name: name.clone(),
            case_span: value.span,
            fields: Vec::new(),
        };
    }

    pub(super) fn bare_arms(&self, matched: Option<&Type>, arms: &mut [MatchArm]) {
        let Some(Type::Named { name, arguments }) = matched else {
            return;
        };
        if !arguments.is_empty() || !self.cases.variants.contains(name) {
            return;
        }
        for arm in arms {
            let MatchPattern::Binding { name: case, span } = &arm.pattern else {
                continue;
            };
            if !self.cases.bare.contains(&(name.clone(), case.clone())) {
                continue;
            }
            arm.pattern = MatchPattern::Variant {
                type_name: name.clone(),
                type_span: *span,
                case_name: case.clone(),
                case_span: *span,
                fields: Vec::new(),
                span: *span,
            };
        }
    }
}
