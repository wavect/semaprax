//! Explicit source tails only when the acyclic compatibility route cannot apply.
use super::*;
use crate::ast::LexicalExitKind;
impl Parser {
    pub(super) fn needs_explicit_lexical_exits(&self, start: usize) -> bool {
        if self
            .tokens
            .get(start)
            .is_none_or(|token| token.kind != TokenKind::LBrace)
        {
            return false;
        }
        let mut depth = 0usize;
        let mut loop_seen = false;
        let mut returning = false;
        for index in start..self.tokens.len() {
            match &self.tokens[index].kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                TokenKind::Ident(name)
                    if matches!(name.as_str(), "break" | "continue")
                        && self
                            .tokens
                            .get(index + 1)
                            .is_some_and(|token| token.kind == TokenKind::Semicolon) =>
                {
                    return true
                }
                TokenKind::Ident(name) if matches!(name.as_str(), "while" | "for") => {
                    loop_seen = true
                }
                TokenKind::Ident(name)
                    if name == "loop"
                        && self
                            .tokens
                            .get(index + 1)
                            .is_some_and(|token| token.kind == TokenKind::LBrace) =>
                {
                    loop_seen = true
                }
                _ if self.starts_return(index) => returning = true,
                TokenKind::Eof => break,
                _ => {}
            }
        }
        (loop_seen && returning) || self.returns_from_match_statement(start)
    }
    /// Whether the block at `start` returns from inside an `if let` chain or
    /// its canonical form, a statement `match … { … };`.
    fn returns_from_match_statement(&self, start: usize) -> bool {
        struct Open {
            /// The block belongs to an `if let` chain.
            chain: bool,
            /// The block holds the arms of a statement `match`.
            arms: bool,
            returned: bool,
        }
        let is = |index: usize, word: &str| matches!(self.tokens.get(index).map(|token| &token.kind), Some(TokenKind::Ident(name)) if name == word);
        let mut open: Vec<Open> = Vec::new();
        let (mut chain, mut arms) = (false, false);
        for index in start..self.tokens.len() {
            match &self.tokens[index].kind {
                TokenKind::LBrace => {
                    open.push(Open {
                        chain,
                        arms,
                        returned: false,
                    });
                    (chain, arms) = (false, false);
                }
                TokenKind::RBrace => {
                    let Some(block) = open.pop() else {
                        return false;
                    };
                    let ends = self.tokens.get(index + 1).map(|token| &token.kind);
                    // Without `;`, a statement `match` is followed by an item.
                    let item = matches!(ends, Some(TokenKind::Semicolon | TokenKind::Int(_)))
                        || matches!(ends, Some(TokenKind::Ident(word)) if !matches!(word.as_str(), "as" | "with"));
                    if block.returned && block.arms && item {
                        return true;
                    }
                    match open.last_mut() {
                        Some(outer) => outer.returned |= block.returned,
                        None => return false,
                    }
                    // The scrutinee of an `if let` may itself end with a block.
                    chain =
                        block.chain && (is(index + 1, "else") || ends == Some(&TokenKind::LBrace));
                    arms = false;
                }
                TokenKind::Semicolon => (chain, arms) = (false, false),
                TokenKind::Eof => return false,
                TokenKind::Ident(name) if name == "if" && is(index + 1, "let") => chain = true,
                TokenKind::Ident(name)
                    if name == "match"
                        && matches!(
                            self.tokens[index - 1].kind,
                            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon
                        ) =>
                {
                    arms = true;
                }
                _ if self.starts_return(index) => {
                    if open.iter().any(|block| block.chain) {
                        return true;
                    }
                    if let Some(block) = open.last_mut() {
                        block.returned = true;
                    }
                }
                _ => {}
            }
        }
        false
    }
    pub(super) fn at_lexical_exit(&self) -> bool {
        self.starts_return(self.cursor)
            || (matches!(&self.current().kind, TokenKind::Ident(name) if matches!(name.as_str(), "break" | "continue"))
                && self
                    .tokens
                    .get(self.cursor + 1)
                    .is_some_and(|token| token.kind == TokenKind::Semicolon))
    }
    pub(super) fn lexical_exit_tail(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.bump().clone();
        let TokenKind::Ident(name) = token.kind else {
            unreachable!("exit lookahead");
        };
        let kind = match name.as_str() {
            "break" => LexicalExitKind::Break,
            "continue" => LexicalExitKind::Continue,
            "return" => LexicalExitKind::Return,
            _ => unreachable!("exit lookahead"),
        };
        let value = if kind == LexicalExitKind::Return {
            self.refuse_returned_value()?;
            let mut value = self.expression(0)?;
            self.expect_return(&mut value, kind)?;
            Some(Box::new(value))
        } else {
            None
        };
        let end = self
            .expect(&TokenKind::Semicolon, "`;` after lexical exit")?
            .span;
        Ok(Expr {
            kind: ExprKind::LexicalExit { kind, value },
            span: token.span.merge(end),
        })
    }
}
