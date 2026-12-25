//! A `str` where this file declares a `string` (`docs/STRING-PLUS-V1.md`).
//!
//! ```text
//! let w: string = words[0];          let w: string = string_from_str(vec_str_at(words, 0usize));
//! let w: string = rows[i].item;      let w: string = string_from_str(vec_field<Sale>(rows, i, "item"));
//! key == user.name                   key == string_as_str(user.name)
//! Sale { item: fields[0] }           Sale { item: string_from_str(vec_str_at(fields, 0usize)) }
//! take(name)                         take(string_from_str(name))
//! string_format("{}", row.item)      string_format("{}", string_from_str(row.item))
//! [w, "x"]          (a Vec<string>)  vec_of<string>(string_from_str(w), "x")
//! string_from_str(s)     (a string)  string_from_str(string_as_str(s))
//! take(user.name)     (user borrowed) take({ let _v = string_as_str(user.name); string_from_str(_v) })
//! ```
//!
//! A `str` owns nothing, so the copy takes nothing from anybody: the owner of
//! the view stays available, a view of a moved owner stays refused, and a
//! value that is a `string` already is never copied, so its move keeps its
//! diagnostic. `string_from_str` of a `string` is the copy it asks for, and the
//! name stays available. Contracts copy nothing and are left as written.

use std::collections::BTreeMap;

use crate::ast::{Expr, ExprKind, FieldDeclaration, Program, Statement, Type, TypeDeclarationKind};

use super::super::casts::is_scalar;
use super::super::println::STR_CALLS;
use super::{call, fresh, take, Pass};

/// The function that copies a text.
const COPY: &str = "string_from_str";

/// The function that lends a text.
const LEND: &str = "string_as_str";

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
            // The `str` of a recursive variant is written as a `string`.
            let holds = |ty: &Type| *ty == Type::String || case.is_some() && *ty == Type::Str;
            for field in fields.iter().filter(|field| holds(&field.ty)) {
                texts.push((case.map(str::to_owned), field.name.clone()));
            }
        }
    }
    known
}

/// The name under which the scope keeps that `name` is a text of a node, which no
/// name of a file can be.
fn shared_name(name: &str) -> String {
    format!("{name}.")
}

/// The same for each text among the names of an arm.
pub(super) fn shared(bound: &[(String, Option<Type>)]) -> Vec<(String, Option<Type>)> {
    let texts = bound.iter().filter(|(_, ty)| *ty == Some(Type::Str));
    texts
        .map(|(name, ty)| (shared_name(name), ty.clone()))
        .collect()
}

/// The scalar and the plain nominal fields of each record and class, by name.
pub(super) type StoredFields = BTreeMap<String, Vec<(String, Type)>>;

pub(super) fn stored_fields(program: &Program) -> StoredFields {
    let mut known = StoredFields::new();
    for declaration in &program.types {
        let (TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. }) =
            &declaration.kind
        else {
            continue;
        };
        let stored = fields.iter().filter(|field| {
            is_scalar(&field.ty)
                || matches!(&field.ty, Type::Named { arguments, .. } if arguments.is_empty())
        });
        let stored = stored.map(|field| (field.name.clone(), field.ty.clone()));
        known.insert(declaration.name.clone(), stored.collect());
    }
    known
}

impl Pass<'_> {
    /// Whether `value` is the name that an arm gave to a text of a node.
    pub(super) fn holds_node_text(&self, value: &Expr) -> bool {
        let ExprKind::Var(read) = &value.kind else {
            return false;
        };
        let shared = shared_name(read);
        let mut names = self.scope.names.iter().rev();
        names
            .find(|(name, _)| name == read || *name == shared)
            .is_some_and(|(name, _)| *name == shared)
    }

    /// Copy `value` when it certainly is a `str`. A block is not: its last
    /// value was copied where it stands.
    pub(super) fn copy_text(&mut self, value: &mut Expr) {
        if self.scope.body && self.builtin(COPY) && self.borrowed_text(value) {
            return self.copy_field(value);
        }
        if self.scope.body && self.builtin(COPY) && self.lent_payload(value) {
            *value = call(COPY, call(LEND, take(value)));
            return;
        }
        let direct = match &value.kind {
            ExprKind::BorrowedUtf8Literal(_) | ExprKind::Var(_) | ExprKind::Project { .. } => true,
            ExprKind::Call { name, .. } => {
                matches!(name.as_str(), "vec_str_at" | "vec_field" | "string_as_str")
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
        if direct {
            *value = call(COPY, take(value));
            self.owners(value);
        } else {
            self.copy_through_a_name(value);
        }
    }

    /// `value`, a text beside a `str` in a comparison, as a view of itself.
    pub(super) fn lend_compared(&mut self, value: &mut Expr) {
        if !self.scope.body || !self.builtin(LEND) {
            return;
        }
        if let ExprKind::String(text) = &mut value.kind {
            value.kind = ExprKind::BorrowedUtf8Literal(std::mem::take(text));
            return;
        }
        let named = matches!(value.kind, ExprKind::Var(_));
        if named && self.certain(value) == Some(Type::String) || self.owned_field(value) {
            *value = call(LEND, take(value));
        }
    }

    /// The copy of the `string` field `value`. A loop copies the field of a
    /// record through a name only.
    fn copy_field(&mut self, value: &mut Expr) {
        *value = call("string_as_str", take(value));
        self.copy_through_a_name(value);
    }

    /// Whether `value` is a `string` field of a parameter that this body
    /// borrows. Nothing moves out of it, so a use that takes a text copies it.
    fn borrowed_text(&self, value: &Expr) -> bool {
        matches!(&value.kind, ExprKind::Project { base, .. }
            if matches!(&base.kind, ExprKind::Var(name) if self.scope.borrowed.contains(name)))
            && self.owned_field(value)
    }

    /// `{ let _v = view; string_from_str(_v) }` for the view `value`.
    fn copy_through_a_name(&mut self, value: &mut Expr) {
        let span = value.span;
        let mut statements = Vec::new();
        let view = self.parser.bind(take(value), &mut statements);
        *value = Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(call(COPY, view)),
            },
            span,
        };
    }

    /// `string_from_str(text)` where `text` certainly is a `string`: a name or
    /// a field is copied and stays, and a new text is the copy already.
    pub(super) fn own_copy(&mut self, value: &mut Expr) {
        let ExprKind::Call { name, args, .. } = &mut value.kind else {
            return;
        };
        let [text] = args.as_mut_slice() else {
            return;
        };
        if *name != COPY || !self.scope.body || !self.builtin(COPY) {
            return;
        }
        if self.owned_field(text) {
            *value = take(text);
            return self.copy_field(value);
        }
        if self.lent_payload(text) {
            *text = call(LEND, take(text));
            return;
        }
        if self.certain(text) != Some(Type::String) {
            return;
        }
        if let ExprKind::String(literal) = &mut text.kind {
            text.kind = ExprKind::BorrowedUtf8Literal(std::mem::take(literal));
        } else if matches!(text.kind, ExprKind::Var(_)) {
            *text = call("string_as_str", take(text));
        } else if fresh(text) {
            let made = take(text);
            *value = made;
        }
    }

    /// Whether `value` is the `string` field of a record that a name holds.
    pub(super) fn owned_field(&self, value: &Expr) -> bool {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return false;
        };
        let ExprKind::Var(_) = &base.kind else {
            return false;
        };
        let Some(Type::Named { name, .. }) = self.certain(base) else {
            return false;
        };
        self.lent_field(base, field).is_none() && self.stores_text(&name, &[], None, field)
    }

    /// The elements of a list literal. A number keeps the typing rules of
    /// `vec_of`; a text is copied where the list holds `string`.
    pub(super) fn listed(&mut self, value: &mut Expr) {
        let ExprKind::VecConstructor { element, value, .. } = &mut value.kind else {
            return;
        };
        let expected = (*element == Type::String).then_some(Type::String);
        let ExprKind::Block { statements, .. } = &mut value.kind else {
            return;
        };
        // The first statement reserves the vector; each other one pushes.
        for statement in statements.iter_mut().skip(1) {
            let Statement::Let { value: push, .. } = statement else {
                continue;
            };
            if let ExprKind::Call { args, .. } = &mut push.kind {
                if let [_, item] = args.as_mut_slice() {
                    self.value(item, expected.as_ref());
                }
            }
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

    /// Whether `field` of a constructor of `ty` refers to a text of a node.
    fn stores_node_text(&self, ty: &str, case: Option<&str>, field: &str) -> bool {
        let (Some(case), Some(fields)) = (case, self.payloads.get(ty)) else {
            return false;
        };
        fields.get(&(case.to_owned(), field.to_owned())) == Some(&Type::Str)
    }

    /// `Cache { cap: 2, n: v.len() }`: a number for a field that the record
    /// declares `usize` or `i64` is read as in `let cap: usize = 2;`.
    fn counting_field(&self, ty: &str, field: &str) -> Option<Type> {
        let mut fields = self.stored.get(ty)?.iter();
        let (_, declared) = fields.find(|(name, _)| name == field)?;
        matches!(declared, Type::Usize | Type::I64).then(|| declared.clone())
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
            // Two nodes share a text: nothing is copied.
            if self.holds_node_text(&field.value) && self.stores_node_text(ty, case, &field.name) {
                continue;
            }
            let text = self.stores_text(ty, arguments, case, &field.name);
            let expected = if text {
                Some(Type::String)
            } else if case.is_none() {
                self.outcome_field(ty, &field.name)
                    .or_else(|| self.counting_field(ty, &field.name))
            } else {
                None
            };
            self.value(&mut field.value, expected.as_ref());
            let counts = match (ty, case, arguments) {
                ("Option", Some("Some"), [held]) | ("Result", Some("Ok"), [held, _]) => {
                    *held == Type::Usize
                }
                _ => false,
            };
            if counts {
                self.counted(&mut field.value);
            }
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

    /// The type of `base.field`, a scalar or another record, when this file
    /// declares the record that `base` is.
    pub(super) fn stored_scalar(&self, base: &Expr, field: &str) -> Option<Type> {
        let Some(Type::Named { name, .. }) = self.certain(base) else {
            return None;
        };
        let mut fields = self.stored.get(&name)?.iter();
        fields
            .find(|(known, _)| known == field)
            .map(|(_, ty)| ty.clone())
    }

    /// Whether the compiler function `name` returns a view.
    pub(super) fn returns_view(name: &str) -> bool {
        STR_CALLS.contains(&name)
    }
}
