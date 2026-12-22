//! `|x| value` as a call argument: parse-level spelling of a typed `fn`
//! closure. The types come from the called function's declaration in this file.

use crate::ast::{Expr, ExprKind, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

use super::Parser;

impl Parser {
    /// The leading `|` or `||` is already consumed.
    pub(super) fn short_closure(&mut self, token: Token) -> Result<Expr, Diagnostic> {
        let Some((parameters, return_type)) = self.expected_closure() else {
            return Err(self.prefix_atom_rejection(&token));
        };
        let mut params = Vec::new();
        if token.kind == TokenKind::Pipe {
            while !self.at(&TokenKind::Pipe) {
                let (name, span) = self.ident("closure parameter name")?;
                let written = if self.take(&TokenKind::Colon) {
                    Some(self.ty()?)
                } else {
                    None
                };
                let expected = parameters.get(params.len());
                let Some(ty) = written.or_else(|| expected.cloned()) else {
                    return Err(self.closure_arity(&token, parameters.len()));
                };
                params.push(crate::ast::ClosureParam { name, ty, span });
                if !self.take(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::Pipe, "`|` after closure parameters")?;
        }
        if params.len() != parameters.len() {
            return Err(self.closure_arity(&token, parameters.len()));
        }
        self.declare_parameters(params.iter().map(|param| (param.name.as_str(), &param.ty)));
        let value = self.expression(0)?;
        let body = match value.kind {
            ExprKind::Block { .. } => value,
            _ => Expr {
                span: value.span,
                kind: ExprKind::Block {
                    statements: Vec::new(),
                    tail: Box::new(value),
                },
            },
        };
        Ok(Expr {
            span: token.span.merge(body.span),
            kind: ExprKind::Closure {
                params,
                return_type,
                body: Box::new(body),
                owning: false,
                retained: false,
                mutable: false,
            },
        })
    }

    fn closure_arity(&self, token: &Token, expected: usize) -> Diagnostic {
        Diagnostic::error(
            "SPX-P106",
            format!("this argument is declared as a function of {expected} parameter(s)"),
            token.span,
        )
        .at_path(&self.path)
    }

    /// The function type the enclosing call declares for the argument whose
    /// `|` was just consumed.
    fn expected_closure(&mut self) -> Option<(Vec<Type>, Type)> {
        let bar = self.cursor.checked_sub(1)?;
        let (open, index) = argument_position(&self.tokens, bar)?;
        let TokenKind::Ident(callee) = &self.tokens.get(open.checked_sub(1)?)?.kind else {
            return None;
        };
        let start = parameter_type(&self.tokens, callee, index)?;
        // Read the declared type where it stands, then return.
        let cursor = std::mem::replace(&mut self.cursor, start);
        let declared = self.ty();
        self.cursor = cursor;
        match declared {
            Ok(Type::Function { parameters, result }) => Some((parameters, *result)),
            _ => None,
        }
    }
}

/// The `(` of the call around `at`, and which argument begins there.
fn argument_position(tokens: &[Token], at: usize) -> Option<(usize, usize)> {
    if !matches!(
        tokens.get(at.checked_sub(1)?)?.kind,
        TokenKind::LParen | TokenKind::Comma
    ) {
        return None;
    }
    let (mut depth, mut commas) = (0usize, 0usize);
    for index in (0..at).rev() {
        match tokens[index].kind {
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => depth += 1,
            TokenKind::LParen if depth == 0 => return Some((index, commas)),
            TokenKind::LBrace | TokenKind::LBracket if depth == 0 => return None,
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth -= 1,
            // Type arguments also separate with commas, so give up on them.
            TokenKind::Lt | TokenKind::Gt if depth == 0 => return None,
            // An earlier `|a, b|` argument would be miscounted.
            TokenKind::Pipe if depth == 0 => return None,
            TokenKind::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    None
}

/// Where the type of parameter `wanted` starts in the only declaration of
/// `name`.
fn parameter_type(tokens: &[Token], name: &str, wanted: usize) -> Option<usize> {
    let word = |index: usize, expected: &str| matches!(tokens.get(index).map(|token| &token.kind), Some(TokenKind::Ident(word)) if word == expected);
    let mut declarations =
        (0..tokens.len()).filter(|index| word(*index, "fn") && word(index + 1, name));
    let start = declarations.next()? + 2;
    if declarations.next().is_some() || tokens.get(start)?.kind != TokenKind::LParen {
        return None;
    }
    let (mut depth, mut commas) = (0usize, 0usize);
    for index in start..tokens.len() {
        match tokens[index].kind {
            TokenKind::LParen | TokenKind::Lt => depth += 1,
            TokenKind::RParen | TokenKind::Gt => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return None;
                }
            }
            TokenKind::Comma if depth == 1 => commas += 1,
            TokenKind::Colon if depth == 1 && commas == wanted => return Some(index + 1),
            TokenKind::LBrace | TokenKind::Eof => return None,
            _ => {}
        }
    }
    None
}
