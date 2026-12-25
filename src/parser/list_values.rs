//! Values whose record or element type the literal itself shows, and an
//! `Option` with a fallback (`docs/LIST-SYNTAX-V1.md`, `docs/SOURCE-SPELLINGS-V1.md`):
//!
//! ```text
//! let v = [1.5, 2.5];              let v = vec_of<f64>(1.5, 2.5);
//! City("Graz", 292)                City { name: "Graz", people: 292 }
//! string_to_i64(t).unwrap_or(0)    match string_to_i64(t) { Some(n) => n, None => 0, }
//! ```

use crate::ast::{
    Expr, ExprKind, FieldInitializer, MatchArm, MatchMode, MatchPattern, MatchPatternField, Span,
    Type, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::casts::is_scalar;
use super::string_plus::word_type;
use super::tuples::is_name;
use super::Parser;

impl Parser {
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
            ExprKind::Call { name, .. } => {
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
            _ => self.scalar_type(item).filter(is_scalar),
        }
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
            _ => false,
        }
    }
}
