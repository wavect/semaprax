//! `law name(inputs) requires guard { proposition }`: a statement over named
//! inputs that may call several functions (`docs/FILE-LAWS-V1.md`).
//!
//! ```text
//! @id("add.commutes")
//! law add_commutes(a: i64, b: i64) { add(a, b) == add(b, a) }
//! ```
//!
//! It parses as an effect-free `bool` function whose `ensures result` states
//! the proposition, and carries [`FunctionAnnex::Law`]. The token pass writes
//! the `fn` and the `-> bool` that the source leaves out, so every other pass
//! sees a function. `law contract` and `law relational` belong to native law
//! files, which keep their own grammar.

use super::declaration_sugar::{at, ident, kind, matching, word};
use super::*;

const SHAPE: &str =
    "write `@id(\"…\") law name(input: i64) requires … { proposition }`; the guard is optional";

/// The index of each `law` and of the `)` after its inputs.
fn laws(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut depth = 0usize;
    for index in 0..tokens.len() {
        match tokens[index].kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        // After an attribute or a declaration, never inside a clause, where a
        // value named `law` may stand before `requires (`.
        let opens = depth == 0
            && index.checked_sub(1).is_some_and(|before| {
                matches!(
                    tokens[before].kind,
                    TokenKind::RParen | TokenKind::RBrace | TokenKind::Semicolon
                ) || ident(tokens, before) == Some("pub")
            });
        if opens
            && ident(tokens, index) == Some("law")
            && ident(tokens, index + 1)
                .is_some_and(|name| !matches!(name, "contract" | "relational"))
            && kind(tokens, index + 2) == Some(&TokenKind::LParen)
        {
            found.extend(matching(tokens, index + 2).map(|close| (index, close)));
        }
    }
    found
}

/// The inserted tokens have the span of the token before them.
pub(super) fn normalize(tokens: Vec<Token>) -> Vec<Token> {
    let laws = laws(&tokens);
    if laws.is_empty() {
        return tokens;
    }
    let mut output = Vec::with_capacity(tokens.len() + 3 * laws.len());
    let mut laws = laws.into_iter().peekable();
    for (index, token) in tokens.into_iter().enumerate() {
        let span = token.span;
        output.push(token);
        let Some(&(start, close)) = laws.peek() else {
            continue;
        };
        if index == start {
            output.push(word("fn", span));
        } else if index == close {
            output.push(at(TokenKind::Arrow, span));
            output.push(word("bool", span));
            laws.next();
        }
    }
    output
}

impl Parser {
    /// The declaration of a module that no other keyword opens.
    pub(super) fn function_or_law(
        &mut self,
        module: &str,
        stable_id: Option<String>,
    ) -> Result<Function, Diagnostic> {
        if self.at_keyword("law") && self.follows(|word| word == "fn") {
            return self.law(module, stable_id);
        }
        match self.foreign_declaration() {
            Some(diagnostic) => Err(diagnostic),
            None => self.function(module, stable_id),
        }
    }

    fn law(&mut self, module: &str, stable_id: Option<String>) -> Result<Function, Diagnostic> {
        let start = self.bump().span;
        let refused = |path: &str, span: Span, message: &str| {
            Diagnostic::error("SPX-P104", message, span)
                .at_path(path)
                .with_help(SHAPE)
        };
        if self.current().span != start {
            return Err(refused(&self.path, start, "a law is written without `fn`"));
        }
        if stable_id.is_none() {
            return Err(refused(&self.path, start, "a law needs an explicit `@id`"));
        }
        // Past `)`, `->` and `bool`, of which the last two are inserted.
        let after = matching(&self.tokens, self.cursor + 2).map(|close| close + 3);
        if let Some(arrow) =
            after.filter(|after| kind(&self.tokens, *after) == Some(&TokenKind::Arrow))
        {
            let span = self.tokens[arrow].span;
            return Err(refused(&self.path, span, "a law has no result type"));
        }
        let mut function = self.function(module, stable_id)?;
        let extra = if !function.effects.is_empty() {
            Some("a law cannot use effects")
        } else if function.yields.is_some()
            || function.follows.is_some()
            || crate::ast::measure::of(&function.body).is_some()
        {
            Some("a law takes only `requires` clauses")
        } else if !function.ensures.is_empty() {
            Some("a law has no `ensures`; its body is the proposition")
        } else if function.params.iter().any(|param| param.name == "result") {
            Some("an input of a law cannot be named `result`")
        } else {
            None
        };
        if let Some(message) = extra {
            return Err(refused(&self.path, function.name_span, message));
        }
        function.follows = Some(Box::new(FunctionAnnex::Law));
        let span = function.proposition().span;
        function.ensures.push(Expr {
            kind: ExprKind::Var("result".to_owned()),
            span,
        });
        Ok(function)
    }
}
