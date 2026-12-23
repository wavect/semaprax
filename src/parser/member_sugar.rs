//! Declaration words that carry no meaning of their own: `pub` before a
//! declaration, and a class method's bare `self`.

use crate::ast::{Param, ParamMode, Span, Type, TypeParameterDeclaration};
use crate::lexer::TokenKind;

use super::Parser;

impl Parser {
    pub(super) fn follows(&self, admitted: impl Fn(&str) -> bool) -> bool {
        matches!(
            self.tokens.get(self.cursor + 1).map(|token| &token.kind),
            Some(TokenKind::Ident(word)) if admitted(word)
        )
    }

    /// `pub fn`, `pub record`: every declaration is already reachable through
    /// its identity.
    pub(super) fn skip_visibility(&mut self) {
        if self.at_keyword("pub") && self.follows(|_| true) {
            self.bump();
        }
    }

    /// In a class, `pub` is dropped only before a method.
    pub(super) fn skip_method_visibility(&mut self) {
        if self.at_keyword("pub") && self.follows(|word| word == "fn") {
            self.bump();
        }
    }

    pub(super) fn class_type(name: &str, parameters: &[TypeParameterDeclaration]) -> Type {
        let named = |name: &str, arguments| Type::Named {
            name: name.to_owned(),
            arguments,
        };
        let arguments = parameters
            .iter()
            .map(|parameter| named(&parameter.name, Vec::new()))
            .collect();
        named(name, arguments)
    }

    /// `self` without a type in a class method is `self: Class`.
    pub(super) fn bare_self(&self, name: &str, span: Span) -> Option<Param> {
        if name != "self" || !matches!(self.current().kind, TokenKind::Comma | TokenKind::RParen) {
            return None;
        }
        Some(Param {
            name: name.to_owned(),
            mode: ParamMode::Value,
            ty: self.class_self.clone()?,
            span,
        })
    }
}
