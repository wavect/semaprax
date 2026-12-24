//! A `str` where this file declares a `string` (`docs/STRING-PLUS-V1.md`).
//!
//! ```text
//! let w: string = words[0];          let w: string = string_from_str(vec_str_at(words, 0usize));
//! Sale { item: fields[0] }           Sale { item: string_from_str(vec_str_at(fields, 0usize)) }
//! take(name)                         take(string_from_str(name))
//! string_format("{}", row.item)      string_format("{}", string_from_str(row.item))
//! ```
//!
//! A `str` owns nothing, so the copy takes nothing from anybody: the owner of
//! the view stays available, a view of a moved owner stays refused, and a
//! value that is a `string` already is never copied, so its move keeps its
//! diagnostic. Contracts copy nothing and are left as written.

use std::collections::BTreeMap;

use crate::ast::{Expr, ExprKind, FieldDeclaration, Program, Type, TypeDeclarationKind};

use super::super::println::STR_CALLS;
use super::{call, take, Pass};

/// The fields declared as `string`, with their variant case, by type name.
pub(super) type TextFields = BTreeMap<String, Vec<(Option<String>, String)>>;

pub(super) fn text_fields(program: &Program) -> TextFields {
    let mut known = TextFields::new();
    for declaration in &program.types {
        let groups: Vec<(Option<&str>, &[FieldDeclaration])> = match &declaration.kind {
            TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. } => {
                vec![(None, fields.as_slice())]
            }
            TypeDeclarationKind::Variant { cases } => cases
                .iter()
                .map(|case| (Some(case.name.as_str()), case.fields.as_slice()))
                .collect(),
            TypeDeclarationKind::Resource { .. } => Vec::new(),
        };
        let texts = known.entry(declaration.name.clone()).or_default();
        for (case, fields) in groups {
            for field in fields.iter().filter(|field| field.ty == Type::String) {
                texts.push((case.map(str::to_owned), field.name.clone()));
            }
        }
    }
    known
}

impl Pass<'_> {
    /// Copy `value` when it certainly is a `str`. A block is not: its last
    /// value was copied where it stands.
    pub(super) fn copy_text(&mut self, value: &mut Expr) {
        let direct = match &value.kind {
            ExprKind::BorrowedUtf8Literal(_) | ExprKind::Var(_) | ExprKind::Project { .. } => true,
            ExprKind::Call { name, .. } => {
                matches!(name.as_str(), "vec_str_at" | "string_as_str")
            }
            _ => return,
        };
        if !self.scope.body || self.certain(value) != Some(Type::Str) {
            return;
        }
        if let ExprKind::BorrowedUtf8Literal(text) = &mut value.kind {
            value.kind = ExprKind::String(std::mem::take(text));
            return;
        }
        let span = value.span;
        let mut view = take(value);
        // Any other computed view is read through a name.
        let mut statements = Vec::new();
        if !direct {
            view = self.parser.bind(view, &mut statements);
        }
        *value = call("string_from_str", view);
        self.owners(value);
        if !statements.is_empty() {
            *value = Expr {
                kind: ExprKind::Block {
                    statements,
                    tail: Box::new(take(value)),
                },
                span,
            };
        }
    }

    /// Whether a constructor of `ty` with `arguments` stores a `string` in
    /// `field`.
    fn stores_text(&self, ty: &str, arguments: &[Type], case: Option<&str>, field: &str) -> bool {
        if let Some(fields) = self.texts.get(ty) {
            return fields
                .iter()
                .any(|(of, name)| of.as_deref() == case && name == field);
        }
        let argument = match (ty, case, field) {
            ("Option", Some("Some"), "value") | ("Result", Some("Ok"), "value") => 0,
            ("Result", Some("Err"), "error") => 1,
            _ => return false,
        };
        arguments.get(argument) == Some(&Type::String)
    }

    /// The field values of a constructor or a record update.
    pub(super) fn constructed(&mut self, value: &mut Expr) {
        let mut updated = None;
        if let ExprKind::UpdateRecord { base, .. } = &mut value.kind {
            self.value(base, None);
            updated = self.certain(base);
        }
        let none: &[Type] = &[];
        let (ty, arguments, case, fields) = match &mut value.kind {
            ExprKind::ConstructRecord {
                type_name,
                type_arguments,
                fields,
                ..
            } => (type_name.as_str(), type_arguments.as_slice(), None, fields),
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                case_name,
                fields,
                ..
            } => (
                type_name.as_str(),
                type_arguments.as_slice(),
                Some(case_name.as_str()),
                fields,
            ),
            ExprKind::UpdateRecord { fields, .. } => match &updated {
                Some(Type::Named { name, arguments }) => {
                    (name.as_str(), arguments.as_slice(), None, fields)
                }
                _ => ("", none, None, fields),
            },
            _ => return,
        };
        for field in fields {
            let text = self.stores_text(ty, arguments, case, &field.name);
            let expected = text.then_some(Type::String);
            self.value(&mut field.value, expected.as_ref());
        }
    }

    /// `row.name` in `for borrow row in rows` is a `str` where the record
    /// declares a `string`. The names of the views follow the name of the row.
    pub(super) fn lend_fields(&mut self, item: &str) {
        let Some(Some(Type::Named { name, .. })) = self.scope.get(item) else {
            return;
        };
        let fields = self.texts.get(name).into_iter().flatten();
        let views: Vec<_> = fields
            .filter(|(case, _)| case.is_none())
            .map(|(_, field)| (format!("{item}.{field}"), Some(Type::Str)))
            .collect();
        self.scope.names.extend(views);
    }

    /// The type of `base.field` when `base` is the row of `lend_fields`.
    pub(super) fn lent_field(&self, base: &Expr, field: &str) -> Option<Type> {
        let ExprKind::Var(row) = &base.kind else {
            return None;
        };
        let view = format!("{row}.{field}");
        let mut names = self.scope.names.iter().rev();
        let (found, ty) = names.find(|(name, _)| name == row || *name == view)?;
        (*found == view).then(|| ty.clone()).flatten()
    }

    /// Whether the compiler function `name` returns a view.
    pub(super) fn returns_view(name: &str) -> bool {
        STR_CALLS.contains(&name)
    }
}
