//! A `match` on a variant of the file that holds a `string` (#3054).
//!
//! ```text
//! match next(n) { Msg::Text { s } => println(s), _ => println("other"), }
//! match own next(n) { Msg::Text { s } => { println(s); 0 }, Msg::Quit {} => { println("other"); 0 }, … }
//!
//! let word = match own m { … s } => s, Msg::Quit {} => "quit", };
//! let mut _if1: string = "";
//! match own m { … s } => { _if1 = s; 0 }, Msg::Quit {} => { _if1 = "quit"; 0 }, }
//! let word = _if1;
//! ```
//!
//! Such a `match` takes or borrows the value, names each case, and its arms
//! yield an `i64` or a `bool` only (`SPX-O111`, `SPX-O117`, `SPX-T216`). What an
//! arm yields otherwise is discarded in a statement, and is assigned to a
//! variable where its type is certain. A `match` that is accepted as written is
//! left alone.

use std::collections::BTreeMap;

use crate::ast::expression_statement::is_generated_name;
use crate::ast::{
    has_no_normal_completion, Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern,
    MatchPatternField, Program, Span, Statement, Type, TypeDeclaration, TypeDeclarationKind,
};

use super::super::owned_arms::unused;
use super::super::param_modes::recursive;
use super::super::tuple_match::by_case::short;
use super::{is_scalar, take, variable, Pass};

/// The cases of a variant and the names of their fields.
pub(super) type Owners = BTreeMap<String, Vec<(String, Vec<String>)>>;

/// Whether `declaration` is a variant whose cases hold a `string` and
/// otherwise scalars.
pub(in crate::parser) fn holds_text(declaration: &TypeDeclaration) -> bool {
    let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
        return false;
    };
    let types = || cases.iter().flat_map(|case| &case.fields);
    declaration.type_parameters.is_empty()
        && types().any(|field| field.ty == Type::String)
        && types().all(|field| field.ty == Type::String || is_scalar(&field.ty))
        && !recursive(declaration)
}

pub(super) fn owners(program: &Program) -> Owners {
    let declarations = program.types.iter().filter(|item| holds_text(item));
    let names = |declaration: &TypeDeclaration| {
        let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
            return Vec::new();
        };
        let cases = cases.iter().map(|case| {
            let fields = case.fields.iter().map(|field| field.name.clone());
            (case.name.clone(), fields.collect())
        });
        cases.collect()
    };
    declarations
        .map(|declaration| (declaration.name.clone(), names(declaration)))
        .collect()
}

fn block(statements: Vec<Statement>, tail: Expr, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Block {
            statements,
            tail: Box::new(tail),
        },
        span,
    }
}

/// Whether `value` leaves its place other than with a value. An assignment and
/// a discarded value hold no `return`.
fn leaves(value: &Expr) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        found |= matches!(
            node.kind,
            ExprKind::LexicalExit { .. } | ExprKind::Try { .. }
        );
    });
    found
}

/// The statements of the arm value `value` and what it yields.
fn parts(value: &mut Expr) -> (Vec<Statement>, Expr) {
    let mut value = take(value);
    let mut statements = Vec::new();
    while let ExprKind::Block {
        statements: more,
        tail,
    } = value.kind
    {
        statements.extend(more);
        value = *tail;
    }
    (statements, value)
}

/// What an arm yields.
fn yielded(value: &Expr) -> &Expr {
    match &value.kind {
        ExprKind::Block { tail, .. } => yielded(tail),
        _ => value,
    }
}

/// The type of the variable that [`Pass::owner_value`] made for `tail`.
pub(in crate::parser) fn made_type<'a>(
    statements: &'a [Statement],
    tail: &Expr,
) -> Option<&'a Type> {
    let ExprKind::Var(read) = &tail.kind else {
        return None;
    };
    match statements.first()? {
        Statement::Let {
            name,
            mutable: true,
            declared,
            ..
        } if name == read && is_generated_name(name) => declared.as_ref(),
        _ => None,
    }
}

/// The name under which the scope keeps that `name` is a text that a borrowed
/// `match` lends, which no name of a file can be.
fn lent_name(name: &str) -> String {
    format!("{name}&")
}

impl Pass<'_> {
    /// The texts that an arm of a `match` in `mode` lends.
    pub(super) fn lent_texts(
        &self,
        mode: MatchMode,
        pattern: &MatchPattern,
    ) -> Vec<(String, Option<Type>)> {
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = pattern
        else {
            return Vec::new();
        };
        if mode != MatchMode::Borrow || !self.owners.contains_key(type_name) {
            return Vec::new();
        }
        let Some(types) = self.payloads.get(type_name) else {
            return Vec::new();
        };
        fields
            .iter()
            .filter(|field| {
                types.get(&(case_name.clone(), field.name.clone())) == Some(&Type::String)
            })
            .map(|field| (lent_name(&field.binding), None))
            .collect()
    }

    /// Whether `value` is the name of such a text.
    pub(super) fn lent_payload(&self, value: &Expr) -> bool {
        let ExprKind::Var(read) = &value.kind else {
            return false;
        };
        let lent = lent_name(read);
        let mut names = self.scope.names.iter().rev();
        names
            .find(|(name, _)| name == read || *name == lent)
            .is_some_and(|(name, _)| *name == lent)
    }

    /// Before the arms are read: the mode of a `match` that has none, and the
    /// cases that a last `_` stands for.
    pub(super) fn owner_cases(
        &mut self,
        mode: &mut MatchMode,
        scrutinee: &Expr,
        arms: &mut Vec<MatchArm>,
    ) {
        if !self.scope.body || arms.iter().any(|arm| arm.guard.is_some()) {
            return;
        }
        let known = match self.certain(scrutinee) {
            Some(Type::Named { name, arguments }) if arguments.is_empty() => name,
            _ => return,
        };
        let Some(cases) = self.owners.get(&known).cloned() else {
            return;
        };
        if *mode == MatchMode::Value {
            // The body decides the mode of a parameter without one, and the
            // `match` with it (`param_modes`).
            let made = match &scrutinee.kind {
                ExprKind::Var(name) => !self.scope.unmoved.contains(name),
                ExprKind::Call { .. } => true,
                _ => false,
            };
            if !made {
                return;
            }
        }
        let Some((last, others)) = arms.split_last() else {
            return;
        };
        let named = |arm: &MatchArm| match &arm.pattern {
            MatchPattern::Variant {
                type_name,
                case_name,
                ..
            } if *type_name == known => Some(case_name.clone()),
            _ => None,
        };
        let Some(mut given) = others.iter().map(named).collect::<Option<Vec<_>>>() else {
            return;
        };
        if let MatchPattern::Wildcard { span } = last.pattern {
            let left: Vec<_> = (cases.iter())
                .filter(|(case, _)| !given.contains(case))
                .cloned()
                .collect();
            if left.is_empty() || left.len() > 1 && !short(&last.value) {
                return;
            }
            let last = arms.pop().expect("a last arm");
            for (case, fields) in left {
                let pattern = self.case_without_names(&known, &case, &fields, span);
                arms.push(MatchArm {
                    pattern,
                    ..last.clone()
                });
            }
        } else {
            let Some(case) = named(last) else {
                return;
            };
            given.push(case);
            if given.len() != cases.len() {
                return;
            }
        }
        if *mode == MatchMode::Value {
            *mode = MatchMode::Own;
        }
    }

    fn case_without_names(
        &mut self,
        ty: &str,
        case: &str,
        fields: &[String],
        span: Span,
    ) -> MatchPattern {
        let fields = fields.iter().enumerate();
        let fields = fields.map(|(index, name)| MatchPatternField {
            name: name.clone(),
            name_span: span,
            // A pattern has one `_`.
            binding: if index == 0 {
                "_".to_owned()
            } else {
                self.parser.discard_name()
            },
            binding_span: span,
            span,
        });
        MatchPattern::Variant {
            type_name: ty.to_owned(),
            type_span: span,
            case_name: case.to_owned(),
            case_span: span,
            fields: fields.collect(),
            span,
        }
    }

    /// The arms of a `match` that takes or borrows such a variant, with the type
    /// that each certainly yields, where one of them is refused.
    fn refused_arms(&self, value: &Expr) -> Option<Vec<Option<Type>>> {
        let ExprKind::Match {
            mode: mode @ (MatchMode::Own | MatchMode::Borrow),
            scrutinee,
            arms,
        } = &value.kind
        else {
            return None;
        };
        let MatchPattern::Variant { type_name, .. } = &arms.first()?.pattern else {
            return None;
        };
        if !self.scope.body || !self.owners.contains_key(type_name) {
            return None;
        }
        let matched = self.certain(scrutinee);
        let types: Vec<Option<Type>> = arms
            .iter()
            .filter(|arm| !has_no_normal_completion(&arm.value))
            .map(|arm| {
                let names = self.bound(*mode, matched.as_ref(), &arm.pattern);
                self.branch(&arm.value, &names)
            })
            .collect();
        let admitted = |ty: &Type| matches!(ty, Type::I64 | Type::Bool);
        let mut known = types.iter().flatten();
        let first = known.clone().next()?;
        known
            .any(|ty| !admitted(ty) || ty != first)
            .then_some(types)
    }

    /// The arms of a `match` that is a statement: their values are discarded.
    pub(super) fn owner_statement(&mut self, value: &mut Expr) {
        if self.refused_arms(value).is_none() {
            return;
        }
        let ExprKind::Match { arms, .. } = &mut value.kind else {
            return;
        };
        let settled = |value: &Expr| {
            matches!(yielded(value).kind, ExprKind::Int(0)) || has_no_normal_completion(value)
        };
        let left = arms.iter().filter(|arm| !settled(&arm.value));
        if { left }.any(|arm| leaves(yielded(&arm.value))) {
            return;
        }
        for arm in arms.iter_mut().filter(|arm| !settled(&arm.value)) {
            let span = arm.value.span;
            let (mut statements, last) = parts(&mut arm.value);
            let at = last.span;
            statements.push(
                self.parser
                    .discard(at, last, None, LetSyntax::ExpressionStatement),
            );
            let zero = Expr {
                kind: ExprKind::Int(0),
                span: at,
            };
            arm.value = block(statements, zero, span);
        }
    }

    /// `value` with a variable for what the arms yield, where it is used.
    pub(super) fn owner_value(&mut self, value: &mut Expr, expected: Option<&Type>) {
        let Some(types) = self.refused_arms(value) else {
            return;
        };
        let mut known = types.iter().flatten();
        let first = known.next().cloned();
        let one = known.all(|ty| Some(ty) == first.as_ref());
        let ty = match (first, expected) {
            (_, Some(ty)) if types.iter().flatten().all(|known| known == ty) => ty.clone(),
            (Some(first), _) if one => first,
            _ => return,
        };
        let start = match &ty {
            Type::String => ExprKind::String(String::new()),
            Type::F32 => ExprKind::Float32(0),
            ty if is_scalar(ty) => match unused(ty, value.span) {
                Some(value) => value.kind,
                None => return,
            },
            _ => return,
        };
        let span = value.span;
        let ExprKind::Match { arms, .. } = &mut value.kind else {
            return;
        };
        if arms
            .iter()
            .any(|arm| !has_no_normal_completion(&arm.value) && leaves(yielded(&arm.value)))
        {
            return;
        }
        let name = self.parser.discard_name();
        for arm in arms {
            if has_no_normal_completion(&arm.value) {
                continue;
            }
            let whole = arm.value.span;
            let (mut statements, last) = parts(&mut arm.value);
            let at = last.span;
            statements.push(Statement::Assign {
                name: name.clone(),
                name_span: at,
                field: None,
                value: last,
                span: at,
            });
            let zero = Expr {
                kind: ExprKind::Int(0),
                span: at,
            };
            arm.value = block(statements, zero, whole);
        }
        let start = Expr { kind: start, span };
        let first = super::binding(name.clone(), true, Some(ty), start);
        let choice = take(value);
        let choice = self
            .parser
            .discard(span, choice, None, LetSyntax::ExpressionStatement);
        *value = block(vec![first, choice], variable(&name, span), span);
    }

    /// The first statements of a value that [`Self::owner_value`] made, which
    /// stand before the statement or the value around it.
    pub(super) fn lifted(value: &mut Expr) -> Vec<Statement> {
        let ExprKind::Block { statements, tail } = &mut value.kind else {
            return Vec::new();
        };
        let made = match (statements.as_slice(), &tail.kind) {
            (
                [Statement::Let {
                    name,
                    mutable: true,
                    declared: Some(_),
                    ..
                }, Statement::Let {
                    syntax: LetSyntax::ExpressionStatement,
                    value,
                    ..
                }],
                ExprKind::Var(read),
            ) => {
                name == read
                    && is_generated_name(name)
                    && matches!(&value.kind, ExprKind::Match { mode, .. } if *mode != MatchMode::Value)
            }
            _ => false,
        };
        if !made {
            return Vec::new();
        }
        let statements = std::mem::take(statements);
        *value = take(tail);
        statements
    }
}
