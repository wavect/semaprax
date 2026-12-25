//! The types that a `match` and an `if` decide (`docs/CASTS-V1.md`): the
//! value an arm binds, and a `let` without a type whose value is a choice.
//!
//! ```text
//! match string_to_i64(w) { Some(n) => { n <= v.len() } … }     n is an i64
//! let k = match find(v) { Some(at) => at, None => 0usize, };   k is a usize
//! ```
//!
//! A payload counts where it is a scalar, or a `string` that the arm owns. A
//! choice has a type where every branch that yields a value certainly has that
//! one; a branch that leaves yields none.

use std::collections::BTreeMap;

use crate::ast::{
    has_no_normal_completion, Expr, ExprKind, MatchMode, MatchPattern, Program, Statement, Type,
    TypeDeclarationKind,
};

use super::cases::binders;
use super::owner_arms::made_type;
use super::{is_scalar, Pass};

/// The type of each case field, by the name of a variant without type
/// parameters.
pub(super) type Payloads = BTreeMap<String, BTreeMap<(String, String), Type>>;

pub(super) fn payloads(program: &Program) -> Payloads {
    let mut known = Payloads::new();
    for declaration in &program.types {
        let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
            continue;
        };
        let fields = known.entry(declaration.name.clone()).or_default();
        if !declaration.type_parameters.is_empty() {
            continue;
        }
        for case in cases {
            for field in &case.fields {
                let key = (case.name.clone(), field.name.clone());
                fields.insert(key, field.ty.clone());
            }
        }
    }
    known
}

impl Pass<'_> {
    /// The names that `pattern` binds with their types, as far as they count,
    /// where a `match` in `mode` reads a value of the type `matched`.
    pub(super) fn bound(
        &self,
        mode: MatchMode,
        matched: Option<&Type>,
        pattern: &MatchPattern,
    ) -> Vec<(String, Option<Type>)> {
        // An arm names its variant. Where nothing else shows the type of the
        // value, only the texts of a node count.
        let named = match pattern {
            MatchPattern::Variant { type_name, .. } if self.payloads.contains_key(type_name) => {
                Some(Type::Named {
                    name: type_name.clone(),
                    arguments: Vec::new(),
                })
            }
            _ => None,
        };
        let known = matched.is_some();
        let Some(matched) = matched.or(named.as_ref()) else {
            return Vec::new();
        };
        let bound = match pattern {
            MatchPattern::Binding { name, .. } => vec![(name, Some(matched))],
            MatchPattern::Variant {
                case_name, fields, ..
            } => fields
                .iter()
                .map(|field| {
                    let ty = self.payload(matched, case_name, &field.name);
                    (&field.binding, ty)
                })
                .collect(),
            _ => Vec::new(),
        };
        // The parser reads a `match` on a value that owns data as `match own`,
        // and its arm owns the payload as that of a by-value `match` does.
        let owned = matches!(mode, MatchMode::Value | MatchMode::Own);
        let counts = |ty: &Type| {
            *ty == Type::Str || known && (is_scalar(ty) || *ty == Type::String && owned)
        };
        bound
            .into_iter()
            .filter(|(name, _)| *name != "_")
            .filter_map(|(name, ty)| {
                Some((name.clone(), Some(ty.filter(|ty| counts(ty))?.clone())))
            })
            .collect()
    }

    fn payload<'t>(&'t self, matched: &'t Type, case: &str, field: &str) -> Option<&'t Type> {
        let Type::Named { name, arguments } = matched else {
            return None;
        };
        if let Some(fields) = self.payloads.get(name) {
            return fields.get(&(case.to_owned(), field.to_owned()));
        }
        match (name.as_str(), case, field) {
            ("Option", "Some", "value") | ("Result", "Ok", "value") => arguments.first(),
            ("Result", "Err", "error") => arguments.get(1),
            _ => None,
        }
    }

    /// The type of the value of a `let`. A choice is read here only, so each
    /// one is walked once for the `let` around it.
    pub(super) fn chosen(&self, value: &Expr) -> Option<Type> {
        self.branch(value, &[])
    }

    /// Whether a branch or an arm of the choice `value` gives a text that a node
    /// holds.
    pub(super) fn gives_node_text(&self, value: &Expr) -> bool {
        matches!(value.kind, ExprKind::If { .. } | ExprKind::Match { .. })
            && self.passes_node_text(value, &mut Vec::new())
    }

    /// `names` are what the arms around `value` bind, with whether each is such a
    /// text.
    fn passes_node_text(&self, value: &Expr, names: &mut Vec<(String, bool)>) -> bool {
        match &value.kind {
            ExprKind::Var(read) => {
                let mut bound = names.iter().rev();
                match bound.find(|(name, _)| name == read) {
                    Some((_, text)) => *text,
                    None => self.holds_node_text(value),
                }
            }
            ExprKind::Block { statements, tail } => {
                let outer = names.len();
                for statement in statements {
                    if let Statement::Let { name, .. } = statement {
                        names.push((name.clone(), false));
                    }
                }
                let found = self.passes_node_text(tail, names);
                names.truncate(outer);
                found
            }
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                self.passes_node_text(then_branch, names)
                    || self.passes_node_text(else_branch, names)
            }
            ExprKind::Match { mode, arms, .. } => arms.iter().any(|arm| {
                let outer = names.len();
                let every = binders(&arm.pattern).into_iter();
                names.extend(every.map(|name| (name.to_owned(), false)));
                let texts = self.bound(*mode, None, &arm.pattern).into_iter();
                names.extend(texts.map(|(name, _)| (name, true)));
                let found = self.passes_node_text(&arm.value, names);
                names.truncate(outer);
                found
            }),
            _ => false,
        }
    }

    /// The type that `value` certainly has, where an arm binds `names`.
    pub(super) fn branch(&self, value: &Expr, names: &[(String, Option<Type>)]) -> Option<Type> {
        let choices: Vec<Option<Type>> = match &value.kind {
            ExprKind::Var(read) => {
                let mut names = names.iter();
                return match names.find(|(name, _)| name == read) {
                    Some((_, ty)) => ty.clone(),
                    None => self.certain(value),
                };
            }
            ExprKind::Block { statements, tail } => {
                return match made_type(statements, tail) {
                    Some(ty) => Some(ty.clone()),
                    None => self.branch(tail, names),
                }
            }
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => [then_branch, else_branch]
                .into_iter()
                .filter(|branch| !has_no_normal_completion(branch))
                .map(|branch| self.branch(branch, names))
                .collect(),
            ExprKind::Match {
                mode,
                scrutinee,
                arms,
            } => {
                let matched = self.certain(scrutinee);
                arms.iter()
                    .filter(|arm| !has_no_normal_completion(&arm.value))
                    .map(|arm| {
                        let mut names = names.to_vec();
                        names.extend(self.bound(*mode, matched.as_ref(), &arm.pattern));
                        self.branch(&arm.value, &names)
                    })
                    .collect()
            }
            _ => return self.certain(value),
        };
        let mut choices = choices.into_iter();
        let first = choices.next()??;
        choices
            .all(|ty| ty.as_ref() == Some(&first))
            .then_some(first)
    }
}
