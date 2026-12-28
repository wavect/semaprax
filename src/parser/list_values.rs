//! Values whose record or element type the literal itself shows, and an
//! `Option` with a fallback (`docs/LIST-SYNTAX-V1.md`, `docs/SOURCE-SPELLINGS-V1.md`):
//!
//! ```text
//! let v = [1.5, 2.5];              let v = vec_of<f64>(1.5, 2.5);
//! City("Graz", 292)                City { name: "Graz", people: 292 }
//! a == b, a != b                   vec_equal_i64(a, b), !vec_equal_i64(a, b)
//! string_to_i64(t).unwrap_or(0)    match string_to_i64(t) { Some(n) => n, None => 0, }
//! ```

use crate::ast::{
    BinaryOp, Expr, ExprKind, FieldInitializer, MatchArm, MatchMode, MatchPattern,
    MatchPatternField, Span, Type, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::casts::is_scalar;
use super::list_syntax::vec_element;
use super::string_plus::word_type;
use super::text_spellings::lists;
use super::tuples::is_name;
use super::Parser;

fn call(name: &str, type_arguments: Vec<Type>, args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments,
            args,
        },
        span,
    }
}

fn is_empty_list(value: &Expr) -> bool {
    matches!(&value.kind, ExprKind::ArrayU8(values) if values.is_empty())
}

fn length_is_zero(list: &Expr, element: Type, span: Span) -> Expr {
    let length = call(
        crate::vec_ops::LEN_NAME,
        vec![element],
        vec![list.clone()],
        span,
    );
    let zero = Expr {
        kind: ExprKind::Usize(0),
        span,
    };
    super::lazy_run::pair(length, BinaryOp::Eq, zero)
}

impl Parser {
    /// `[]` as a row of a list, an argument or a pushed value, where `expected`
    /// is a list: `vec_of<T>()`. It is replaced as soon as it is read, so that
    /// canonical text gives the generated names in the same order.
    pub(super) fn empty_list_as(
        &mut self,
        value: &mut Expr,
        expected: Option<&Type>,
    ) -> Result<(), Diagnostic> {
        if !self.in_function_body || !is_empty_list(value) {
            return Ok(());
        }
        if let Some(element) = expected.and_then(vec_element).cloned() {
            *value = self.vec_constructor(vec![element], Vec::new(), value.span)?;
        }
        Ok(())
    }

    /// `a == b` and `a != b` of two vectors whose element type the source spells:
    /// a call of the function that compares them. A list literal stands
    /// where the other side declares its element type. `None` keeps the comparison.
    pub(super) fn compared_lists(
        &mut self,
        left: &mut Expr,
        op: BinaryOp,
        right: &mut Expr,
    ) -> Option<Expr> {
        if !matches!(op, BinaryOp::Eq | BinaryOp::Ne) || !self.in_function_body {
            return None;
        }
        let span = left.span.merge(right.span);
        let (first, second) = (self.compared_element(left), self.compared_element(right));
        let equal = match (first, second) {
            // `[]` is written like an empty byte array.
            (Some(element), None) if is_empty_list(right) => length_is_zero(left, element, span),
            (None, Some(element)) if is_empty_list(left) => length_is_zero(right, element, span),
            (Some(first), Some(second)) => {
                let element = if matches!(left.kind, ExprKind::VecConstructor { .. }) {
                    second
                } else {
                    first
                };
                let name = lists::equal(&element)?;
                self.expect_list(left, &element).ok()?;
                self.expect_list(right, &element).ok()?;
                self.strings.text_methods.read(name, span);
                call(name, Vec::new(), vec![left.clone(), right.clone()], span)
            }
            _ => return None,
        };
        if op == BinaryOp::Eq {
            return Some(equal);
        }
        Some(Expr {
            kind: ExprKind::Unary {
                op: UnaryOp::Not,
                value: Box::new(equal),
            },
            span,
        })
    }

    fn compared_element(&mut self, value: &Expr) -> Option<Type> {
        match self.list_element(value) {
            None => vec_element(&self.field_list(value)?).cloned(),
            element => element,
        }
    }

    /// The type that every element of a list literal shows: a scalar, a record
    /// or a vector of those. Elements of two types have none.
    pub(super) fn shown_element(&self, items: &[Expr]) -> Option<Type> {
        let (first, others) = items.split_first()?;
        let element = self.shown_type(first)?;
        others
            .iter()
            .all(|item| self.shown_type(item).as_ref() == Some(&element))
            .then_some(element)
    }

    /// The type of a value that a list or map without a written type takes.
    pub(super) fn shown_value(&mut self, value: &Expr) -> Option<Type> {
        if self.is_string_text(value) || self.is_str_text(value) {
            return Some(Type::String);
        }
        if let Some(ty) = self.shown_type(value) {
            return Some(ty);
        }
        match &value.kind {
            ExprKind::Var(name) => self
                .strings
                .declared(name, self.cursor)
                .filter(|ty| matches!(ty, Type::Named { .. }))
                .cloned(),
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } => {
                // `out.push(rows[i])` of a record.
                if let [element @ Type::Named { arguments, .. }] = type_arguments.as_slice() {
                    let read =
                        name == crate::vec_ops::GET_NAME || name == crate::vec_ops::CLONE_AT_NAME;
                    if read && arguments.is_empty() && !self.introduces(name) {
                        return Some(element.clone());
                    }
                }
                if let Some(element) = self.list_element(value) {
                    return Some(Type::Named {
                        name: "Vec".to_owned(),
                        arguments: vec![element],
                    });
                }
                // The result of a generic function is a name of its own.
                let at = self.strings.declaration(name)?;
                let plain = self.tokens.get(at)?.kind == TokenKind::LParen;
                self.known_call(name)
                    .filter(|_| plain)
                    .map(|word| word_type(&word))
            }
            ExprKind::Block { tail, .. } => self.shown_value(tail),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let ty = self.shown_value(then_branch)?;
                (self.shown_value(else_branch)? == ty).then_some(ty)
            }
            ExprKind::Project { .. } => self.field_type(value),
            // `xs.map(|x| x > 1)`.
            ExprKind::Unary {
                op: UnaryOp::Not, ..
            } => Some(Type::Bool),
            ExprKind::Binary { op, .. } => matches!(
                op,
                BinaryOp::Eq
                    | BinaryOp::Ne
                    | BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
                    | BinaryOp::And
                    | BinaryOp::Or
            )
            .then_some(Type::Bool),
            _ => None,
        }
    }

    fn shown_type(&self, item: &Expr) -> Option<Type> {
        match &item.kind {
            ExprKind::VecConstructor { element, .. } => Some(Type::Named {
                name: "Vec".to_owned(),
                arguments: vec![element.clone()],
            }),
            ExprKind::ConstructRecord {
                type_name,
                type_arguments,
                ..
            } if type_arguments.is_empty()
                && (is_name(type_name) || self.record_opens(type_name).is_some()) =>
            {
                Some(word_type(type_name))
            }
            // `[Shape::Circle { r: 1.0 }]` of a variant of this file.
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } if type_arguments.is_empty() && self.declares_variant(type_name) => {
                Some(word_type(type_name))
            }
            _ => self.scalar_type(item).filter(is_scalar),
        }
    }

    /// Whether this file has `variant name { … }`, without type parameters.
    pub(super) fn declares_variant(&self, name: &str) -> bool {
        let word = |at: usize, name: &str| matches!(self.tokens.get(at).map(|token| &token.kind), Some(TokenKind::Ident(word)) if word == name);
        (1..self.tokens.len()).any(|at| {
            word(at, name)
                && word(at - 1, "variant")
                && self.tokens.get(at + 1).map(|token| &token.kind) == Some(&TokenKind::LBrace)
        })
    }

    /// The names that a pattern of a variant of this file gives to payloads
    /// whose type the declaration spells, with their types: a scalar, as in
    /// `Shape::Circle { r } => r as i64`, a list, a map, a set or an `Option`,
    /// as in `Made::Built { steps } => steps[0]`, and in `match own` a text.
    pub(super) fn case_scalars(
        &self,
        pattern: &MatchPattern,
        mode: MatchMode,
    ) -> Vec<(String, Type)> {
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = pattern
        else {
            return Vec::new();
        };
        let word = |at: usize| match self.tokens.get(at).map(|token| &token.kind) {
            Some(TokenKind::Ident(word)) => Some(word.as_str()),
            _ => None,
        };
        let opens =
            |at: usize| self.tokens.get(at).map(|token| &token.kind) == Some(&TokenKind::LBrace);
        let body = |open: usize| open + 1..self.strings.closing(open).min(self.tokens.len());
        let Some(owner) = (1..self.tokens.len()).find(|at| {
            word(*at) == Some(type_name) && word(at - 1) == Some("variant") && opens(at + 1)
        }) else {
            return Vec::new();
        };
        let Some(case) = body(owner + 1).find(|at| word(*at) == Some(case_name) && opens(at + 1))
        else {
            return Vec::new();
        };
        body(case + 1)
            .filter(|at| self.tokens[*at].kind == TokenKind::Colon)
            .filter_map(|at| {
                let name = word(at - 1)?;
                let field = fields.iter().find(|field| field.name == name)?;
                let ty = match super::casts::scalar_word(word(at + 1)?) {
                    Some(scalar) => scalar,
                    None => {
                        let (ty, behind) = super::tuples::type_at(&self.tokens, at + 1, 3)?;
                        let ends = matches!(
                            self.tokens.get(behind).map(|token| &token.kind),
                            Some(TokenKind::Comma | TokenKind::RBrace)
                        );
                        let known = match &ty {
                            // A borrowed text is a view, which the arm reads as one.
                            Type::String => mode == MatchMode::Own,
                            Type::StringMap => true,
                            Type::Named { arguments, .. } => !arguments.is_empty(),
                            _ => false,
                        };
                        if !ends || !known {
                            return None;
                        }
                        ty
                    }
                };
                (field.binding != "_").then(|| (field.binding.clone(), ty))
            })
            .collect()
    }

    /// `City("Graz", 292)`: a call of a record of this file, one argument for
    /// each field in the order of the declaration.
    pub(super) fn positional_record(
        &self,
        name: &str,
        type_arguments: &[Type],
        args: &mut Vec<Expr>,
        type_span: Span,
        span: Span,
    ) -> Result<Option<Expr>, Diagnostic> {
        if !type_arguments.is_empty()
            || self.strings.declares_function(name)
            || self.strings.declared(name, self.cursor).is_some()
        {
            return Ok(None);
        }
        let Some(open) = self.record_opens(name) else {
            return Ok(None);
        };
        let names = self.field_names(open);
        if names.len() != args.len() {
            return Err(Diagnostic::error(
                "SPX-P106",
                format!(
                    "`{name}` has {} fields, and this call has {} values",
                    names.len(),
                    args.len()
                ),
                span,
            )
            .at_path(&self.path)
            .with_help(format!(
                "write every field in the order of the record: `{name}({})`",
                names.join(", ")
            )));
        }
        let fields = names
            .into_iter()
            .zip(args.drain(..))
            .map(|(field, value)| FieldInitializer {
                name: field.to_owned(),
                name_span: value.span,
                span: value.span,
                value,
            })
            .collect();
        Ok(Some(Expr {
            kind: ExprKind::ConstructRecord {
                type_name: name.to_owned(),
                type_span,
                type_arguments: Vec::new(),
                fields,
            },
            span,
        }))
    }

    /// The names of the fields between the `{` at `open` and its `}`.
    fn field_names(&self, open: usize) -> Vec<&str> {
        let end = self.strings.closing(open).min(self.tokens.len());
        (open + 1..end)
            .filter(|index| self.tokens[*index].kind == TokenKind::Colon)
            .filter_map(|index| match &self.tokens[index - 1].kind {
                TokenKind::Ident(name) => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }

    /// `option.unwrap_or(fallback)` of a scalar whose `Option` the source
    /// shows. The fallback is a literal or a name, so reading it only for `None`
    /// cannot be observed.
    pub(super) fn unwrapped_or(
        &mut self,
        receiver: &Expr,
        fallback: &Expr,
        span: Span,
    ) -> Option<Expr> {
        let plain = match &fallback.kind {
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            } => value.as_ref(),
            _ => fallback,
        };
        let settled = matches!(
            plain.kind,
            ExprKind::Var(_)
                | ExprKind::Int(_)
                | ExprKind::Int32(_)
                | ExprKind::Uint32(_)
                | ExprKind::Uint8(_)
                | ExprKind::Usize(_)
                | ExprKind::Float64(_)
                | ExprKind::Float32(_)
                | ExprKind::Char(_)
                | ExprKind::Bool(_)
        );
        if !settled || !self.scalar_option(receiver) {
            return None;
        }
        let at = receiver.span;
        let binding = self.discard_name();
        let case = |case_name: &str, fields: Vec<MatchPatternField>| MatchPattern::Variant {
            type_name: "Option".to_owned(),
            type_span: at,
            case_name: case_name.to_owned(),
            case_span: at,
            fields,
            span: at,
        };
        let some = case(
            "Some",
            vec![MatchPatternField {
                name: "value".to_owned(),
                name_span: at,
                binding: binding.clone(),
                binding_span: at,
                span: at,
            }],
        );
        let arm = |pattern, value: Expr| MatchArm {
            pattern,
            guard: None,
            span: value.span,
            value,
        };
        let value = Expr {
            kind: ExprKind::Var(binding),
            span: at,
        };
        Some(Expr {
            kind: ExprKind::Match {
                mode: MatchMode::Value,
                scrutinee: Box::new(receiver.clone()),
                arms: vec![
                    arm(some, value),
                    arm(case("None", Vec::new()), fallback.clone()),
                ],
            },
            span,
        })
    }

    /// Whether the source shows `value` as an `Option` of a scalar.
    fn scalar_option(&mut self, value: &Expr) -> bool {
        let scalar = |ty: &Type| {
            matches!(ty, Type::Named { name, arguments }
                if name == "Option" && matches!(arguments.as_slice(), [one] if is_scalar(one)))
        };
        match &value.kind {
            // A block that named a view around the call.
            ExprKind::Block { tail, .. } => self.scalar_option(tail),
            // `v.iter().max()`: both branches construct the `Option`.
            ExprKind::If { .. } => super::method_calls::in_place::optional(value)
                .as_ref()
                .is_some_and(scalar),
            ExprKind::Var(name) => self.strings.declared(name, self.cursor).is_some_and(scalar),
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if type_arguments.is_empty() => {
                if matches!(name.as_str(), "string_to_i64" | "string_to_f64")
                    && !self.introduces(name)
                {
                    return true;
                }
                self.declared_result(name, "Option")
                    .as_ref()
                    .is_some_and(scalar)
            }
            // `memo[i]` of a `Vec<Option<S>>` (#3055).
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if name == crate::vec_ops::GET_NAME => type_arguments.first().is_some_and(scalar),
            _ => false,
        }
    }
}
