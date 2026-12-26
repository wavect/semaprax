//! Prelude constructor and pattern shorthand, resolved from declared types.
//!
//! `Some(x)`, `None`, `Ok(v)`, `Err(e)` and a constructor without its type
//! arguments normalize to the explicit form `Option<i64>::Some { value: x }`.
//! Only a type the source declares supplies the arguments: a function result,
//! in its tail positions and `return` operands, or a `let name: T`, and once the
//! whole file is read also a parameter, a record field or an assigned name
//! (`inferred/outcomes.rs`). Nothing is inferred from values, so every later stage sees explicit constructors and
//! canonical text prints them. A file that itself declares one of the short
//! names keeps its own meaning for that name.

use crate::ast::{
    Expr, ExprKind, FieldInitializer, LexicalExitKind, MatchArm, MatchPattern, MatchPatternField,
    Span, Type,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

use super::{list_syntax::vec_element, tuples, Parser};

const SHORT_NAMES: [&str; 4] = ["Some", "None", "Ok", "Err"];
/// Which of [`SHORT_NAMES`] a file declares.
pub(super) type OwnNames = [bool; 4];

/// One pass over the tokens: a short name declared as a function, type, local,
/// parameter, field, or import alias keeps its own meaning in the whole file.
pub(super) fn own_names(tokens: &[Token]) -> OwnNames {
    let mut own = [false; 4];
    for (index, token) in tokens.iter().enumerate() {
        let TokenKind::Ident(word) = &token.kind else {
            continue;
        };
        let Some(short) = SHORT_NAMES.iter().position(|short| short == word) else {
            continue;
        };
        let introduced = index
            .checked_sub(1)
            .is_some_and(|before| match &tokens[before].kind {
                TokenKind::Ident(word) => matches!(
                    word.as_str(),
                    "fn" | "let"
                        | "mut"
                        | "as"
                        | "record"
                        | "class"
                        | "variant"
                        | "resource"
                        | "for"
                        | "own"
                        | "borrow"
                        | "at"
                ),
                _ => false,
            });
        // `if let Some(v) = …` matches a case; it declares no local.
        let matched = index.checked_sub(2).is_some_and(|before| {
            matches!(&tokens[before].kind, TokenKind::Ident(word) if word == "if")
                && matches!(&tokens[before + 1].kind, TokenKind::Ident(word) if word == "let")
        });
        own[short] |= introduced && !matched
            || tokens
                .get(index + 1)
                .is_some_and(|after| after.kind == TokenKind::Colon);
    }
    own
}

/// The prelude type, case, and payload field of a short name.
fn short_name(name: &str) -> Option<(&'static str, Option<&'static str>)> {
    match name {
        "Some" => Some(("Option", Some("value"))),
        "None" => Some(("Option", None)),
        "Ok" => Some(("Result", Some("value"))),
        "Err" => Some(("Result", Some("error"))),
        _ => None,
    }
}

/// The payload field of a qualified prelude case, for `Option::Some(x)`.
pub(super) fn payload_field(type_name: &str, case_name: &str) -> Option<&'static str> {
    short_name(case_name)
        .filter(|(owner, _)| *owner == type_name)
        .and_then(|(_, field)| field)
}

impl Parser {
    pub(super) fn declares(&self, name: &str) -> bool {
        SHORT_NAMES
            .iter()
            .position(|short| *short == name)
            .is_some_and(|index| self.own_short_names[index])
    }

    /// Supply `expected` to the constructors and list literals in the tail
    /// positions of `root`.
    pub(super) fn expect_constructors(
        &mut self,
        root: &mut Expr,
        expected: &Type,
    ) -> Result<(), Diagnostic> {
        if matches!(expected, Type::ArrayU8(_)) {
            return self.refuse_list_as_bytes(root);
        }
        let Type::Named {
            name: type_name,
            arguments,
        } = expected
        else {
            return Ok(());
        };
        if arguments.is_empty() && !tuples::is_name(type_name) {
            return Ok(());
        }
        let mut pending = vec![&mut *root];
        while let Some(value) = pending.pop() {
            self.expand_short_constructor(value, type_name);
            if let Some(element) = vec_element(expected) {
                self.expect_list(value, element)?;
            }
            self.expect_tuple(value, type_name);
            // The list in `Ok([n, n])` is the list of the declared outcome
            // (#3082): no `let` says the type of a name that an arm binds.
            if let ExprKind::ConstructVariant {
                type_name: name,
                case_name,
                fields,
                ..
            } = &mut value.kind
            {
                let payload = match (name.as_str(), case_name.as_str(), arguments.as_slice()) {
                    ("Result", "Ok", [payload, _])
                    | ("Result", "Err", [_, payload])
                    | ("Option", "Some", [payload]) => Some(payload),
                    _ => None,
                };
                if let (true, Some(element), [field]) = (
                    name == type_name,
                    payload.and_then(vec_element),
                    fields.as_mut_slice(),
                ) {
                    self.expect_list(&mut field.value, element)?;
                }
            }
            match &mut value.kind {
                ExprKind::Block { tail, .. } => pending.push(tail),
                ExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    pending.push(then_branch);
                    pending.push(else_branch);
                }
                ExprKind::Match { arms, .. } => {
                    pending.extend(arms.iter_mut().map(|arm| &mut arm.value));
                }
                ExprKind::ConstructVariant {
                    type_name: name,
                    type_arguments,
                    ..
                }
                | ExprKind::ConstructRecord {
                    type_name: name,
                    type_arguments,
                    ..
                } if name == type_name && type_arguments.is_empty() => {
                    type_arguments.clone_from(arguments);
                }
                ExprKind::Call {
                    name,
                    type_arguments,
                    ..
                } if type_name == "Map" && name == "map_new" && type_arguments.is_empty() => {
                    type_arguments.clone_from(arguments);
                }
                _ => {}
            }
        }
        self.split_owned_arms(root, type_name, arguments);
        Ok(())
    }

    pub(super) fn expand_short_constructor(&self, value: &mut Expr, expected: &str) {
        let name = match &value.kind {
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } if type_arguments.is_empty() && args.len() == 1 => name,
            ExprKind::Var(name) => name,
            _ => return,
        };
        let Some((owner, field)) = short_name(name) else {
            return;
        };
        let called = matches!(value.kind, ExprKind::Call { .. });
        if owner != expected || called != field.is_some() || self.declares(name) {
            return;
        }
        let span = value.span;
        let kind = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
        let (case_name, payload) = match kind {
            ExprKind::Call { name, mut args, .. } => (name, args.pop()),
            ExprKind::Var(name) => (name, None),
            _ => unreachable!("matched above"),
        };
        value.kind = ExprKind::ConstructVariant {
            type_name: owner.to_owned(),
            type_span: span,
            type_arguments: Vec::new(),
            case_name,
            case_span: span,
            fields: field
                .zip(payload)
                .map(|(field, payload)| positional(field, payload))
                .into_iter()
                .collect(),
        };
    }

    /// `Some(name)` and `Option::Some(name)` where a pattern was parsed up to
    /// its `(`. Anything else keeps the established diagnostic.
    pub(super) fn positional_pattern(
        &mut self,
        type_name: Option<(&str, Span)>,
        (case_name, case_span): (&str, Span),
    ) -> Result<Option<MatchPattern>, Diagnostic> {
        if !self.at(&TokenKind::LParen) {
            return Ok(None);
        }
        let Some((owner, Some(field))) = short_name(case_name) else {
            return Ok(None);
        };
        if type_name.is_some_and(|(name, _)| name != owner)
            || (type_name.is_none() && self.declares(case_name))
        {
            return Ok(None);
        }
        let simple = matches!(
            self.tokens.get(self.cursor + 1).map(|token| &token.kind),
            Some(TokenKind::Ident(_))
        ) && matches!(
            self.tokens.get(self.cursor + 2).map(|token| &token.kind),
            Some(TokenKind::RParen)
        );
        if !simple {
            return Ok(None);
        }
        self.bump();
        let (binding, binding_span) = self.ident("variant pattern binding name")?;
        let end = self.expect(&TokenKind::RParen, "`)` after payload")?.span;
        let type_span = type_name.map_or(case_span, |(_, span)| span);
        Ok(Some(MatchPattern::Variant {
            type_name: owner.to_owned(),
            type_span,
            case_name: case_name.to_owned(),
            case_span,
            fields: vec![MatchPatternField {
                name: field.to_owned(),
                name_span: binding_span,
                binding,
                binding_span,
                span: binding_span,
            }],
            span: type_span.merge(end),
        }))
    }

    /// A bare `None` arm beside an `Option::Some` arm is the empty case. Alone
    /// it stays the whole-value binding it always was.
    pub(super) fn settle_none_arms(&self, arms: &mut [MatchArm]) {
        let beside_some = arms.iter().any(|arm| {
            matches!(&arm.pattern, MatchPattern::Variant { type_name, .. } if type_name == "Option")
        });
        if !beside_some || self.declares("None") {
            return;
        }
        for arm in arms {
            let MatchPattern::Binding { name, span } = &arm.pattern else {
                continue;
            };
            if name != "None" {
                continue;
            }
            let span = *span;
            arm.pattern = MatchPattern::Variant {
                type_name: "Option".to_owned(),
                type_span: span,
                case_name: "None".to_owned(),
                case_span: span,
                fields: Vec::new(),
                span,
            };
        }
    }

    /// `if let None = …` names the empty case; no other arm can say so.
    pub(super) fn bare_none(&self, pattern: MatchPattern) -> MatchPattern {
        match pattern {
            MatchPattern::Binding { name, span } if name == "None" && !self.declares("None") => {
                MatchPattern::Variant {
                    type_name: "Option".to_owned(),
                    type_span: span,
                    case_name: name,
                    case_span: span,
                    fields: Vec::new(),
                    span,
                }
            }
            pattern => pattern,
        }
    }

    /// Record the declared result for `return` operands of this body.
    pub(super) fn expect_return(
        &mut self,
        value: &mut Expr,
        kind: LexicalExitKind,
    ) -> Result<(), Diagnostic> {
        if kind == LexicalExitKind::Return {
            if let Some(expected) = self.return_type.clone() {
                self.expect_constructors(value, &expected)?;
            }
        }
        Ok(())
    }
}

pub(super) fn positional(field: &str, value: Expr) -> FieldInitializer {
    FieldInitializer {
        name: field.to_owned(),
        name_span: value.span,
        span: value.span,
        value,
    }
}
