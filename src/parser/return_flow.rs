//! Acyclic function guard returns, normalized without a new runtime exit.
//!
//! Each missing-else continuation is moved exactly once, never cloned. A
//! returning arm becomes an ordinary value arm, so postconditions, result
//! staging, ownership and cleanup stay under the existing independent gates.
//! Loops, closures and returns embedded in value expressions remain closed.

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::statement_if::IfTest;
use super::{for_loop, statement_if, Parser};

mod match_tail;
mod preflight;

impl Parser {
    pub(super) fn function_return_body(&mut self) -> Result<Expr, Diagnostic> {
        let before = self.explicit_lexical_exits;
        self.explicit_lexical_exits = false;
        if !self.needs_explicit_lexical_exits(self.cursor) {
            let result = if self.return_in_block(self.cursor) {
                self.guarded_function_body()
            } else {
                self.acyclic_function_return_body()
            };
            self.explicit_lexical_exits = before;
            return result;
        }
        let cursor = self.cursor;
        let checkpoint = self.discards.checkpoint();
        let legacy = self.acyclic_function_return_body();
        // A terminal choice that returns from every arm has no continuation.
        // Retrying as a statement match would silently admit unreachable code.
        if legacy.is_ok() || legacy.as_ref().is_err_and(|error| error.code == "SPX-P209") {
            self.discards.finish(checkpoint, legacy.is_err());
            self.explicit_lexical_exits = before;
            return legacy;
        }
        self.discards.finish(checkpoint, true);
        self.cursor = cursor;
        self.explicit_lexical_exits = true;
        let result = self.block("function body");
        self.explicit_lexical_exits = before;
        result
    }

    /// A final `if` or `match` may return from one arm and give its value in
    /// another, and a statement `if` may return from some arms while the others
    /// go on. The normalization has no form for either, the explicit exits do.
    /// Every other body keeps the diagnostic of the normalization.
    fn guarded_function_body(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.cursor;
        let checkpoint = self.discards.checkpoint();
        let refused = match self.acyclic_function_return_body() {
            Err(refused) if matches!(refused.code, "SPX-P106" | "SPX-P210") => refused,
            result => {
                self.discards.finish(checkpoint, result.is_err());
                return result;
            }
        };
        self.discards.finish(checkpoint, true);
        let stopped = std::mem::replace(&mut self.cursor, start);
        self.explicit_lexical_exits = true;
        let explicit = self.block("function body");
        self.explicit_lexical_exits = false;
        match explicit {
            Ok(body)
                if ends_in_returning_choice(&body)
                    || (refused.code == "SPX-P210" && returns_from_statements(&body)) =>
            {
                Ok(body)
            }
            _ => {
                self.cursor = stopped;
                Err(refused)
            }
        }
    }

    fn acyclic_function_return_body(&mut self) -> Result<Expr, Diagnostic> {
        if !self.return_in_block(self.cursor) {
            return self.block("function body");
        }
        self.guard_return_preflight()?;
        let start = self
            .expect(&TokenKind::LBrace, "`{` before function body")?
            .span;
        self.return_body_after_open(start, false, 0)
    }

    fn return_body_after_open(
        &mut self,
        start: Span,
        require_return: bool,
        depth: usize,
    ) -> Result<Expr, Diagnostic> {
        if depth >= super::depth::MAX_SOURCE_NESTING {
            return Err(self
                .error_here(
                    "SPX-P207",
                    "guard-return normalization exceeds the source nesting bound",
                )
                .with_help("split the guard chain into named helper functions"));
        }
        let mut statements = Vec::new();
        loop {
            if self.starts_return(self.cursor) {
                self.bump();
                self.refuse_returned_value()?;
                let value = self.expression(0)?;
                self.expect(&TokenKind::Semicolon, "`;` after return value")?;
                let end = self.return_end()?;
                return Ok(block(start.merge(end), statements, value));
            }
            if self.at_keyword("if") {
                let guard_start = self.keyword("if")?.span;
                let test = self.if_test()?;
                if self.return_in_block(self.cursor) {
                    let (value, consumed_end) =
                        self.return_guard_after_test(guard_start, test, require_return, depth + 1)?;
                    let end = match consumed_end {
                        Some(end) => end,
                        None => self.return_end()?,
                    };
                    return Ok(block(start.merge(end), statements, value));
                }
                if self.alternative_returns(self.cursor) {
                    return Err(self.required_guard_return());
                }
                match self.statement_if_after_test(guard_start, test)? {
                    statement_if::IfItem::Statement(statement) => statements.push(statement),
                    statement_if::IfItem::Value(value) => {
                        let value = match self.scalar_statement(value, false)? {
                            statement_if::IfItem::Statement(statement) => {
                                statements.push(statement);
                                continue;
                            }
                            statement_if::IfItem::Value(value) => value,
                        };
                        if require_return {
                            return Err(self.required_guard_return());
                        }
                        let (_, value, end) = self.block_tail_end(Vec::new(), value)?;
                        return Ok(block(
                            start.merge(end),
                            statements,
                            value.expect("value tail"),
                        ));
                    }
                }
                continue;
            }
            if self.at_keyword("match") {
                let match_start = self.bump().span;
                let (value, returning) = self.return_match_tail(match_start, depth + 1)?;
                if returning {
                    let end = self.return_end()?;
                    return Ok(block(start.merge(end), statements, value));
                }
                match self.after_match(start, &mut statements, value, require_return)? {
                    BodyItem::Next => continue,
                    BodyItem::Value(value) => return Ok(value),
                }
            }
            match self.body_item(start, &mut statements, require_return)? {
                BodyItem::Next => {}
                BodyItem::Value(value) => return Ok(value),
            }
        }
    }

    /// What follows a `match` that does not return: it is a statement, or it
    /// begins the value of the body.
    #[inline(never)]
    fn after_match(
        &mut self,
        start: Span,
        statements: &mut Vec<Statement>,
        value: Expr,
        require_return: bool,
    ) -> Result<BodyItem, Diagnostic> {
        let value = match self.unit_match_statement(value, false, false)? {
            Ok(statement) => {
                statements.push(statement);
                return Ok(BodyItem::Next);
            }
            Err(value) => value,
        };
        // A suffix match with no explicit returns keeps the complete
        // ordinary postfix/binary tail grammar; it is parsed once.
        let value = self.postfix(value, true)?;
        let value = self.binary_continuation(value, 0, true)?;
        let value = match self.scalar_statement(value, false)? {
            statement_if::IfItem::Statement(statement) => {
                statements.push(statement);
                return Ok(BodyItem::Next);
            }
            statement_if::IfItem::Value(value) => value,
        };
        if require_return {
            return Err(self.required_guard_return());
        }
        let (_, value, end) = self.block_tail_end(Vec::new(), value)?;
        Ok(BodyItem::Value(block(
            start.merge(end),
            std::mem::take(statements),
            value.expect("value tail"),
        )))
    }

    /// One statement of a body that is no returning `if` or `match`, or its
    /// value. The caller recurses for each returning arm, so what a plain
    /// statement needs stays out of its frame.
    #[inline(never)]
    fn body_item(
        &mut self,
        start: Span,
        statements: &mut Vec<Statement>,
        require_return: bool,
    ) -> Result<BodyItem, Diagnostic> {
        if self.at_tuple_statement() {
            self.tuple_statement(statements)?;
            return Ok(BodyItem::Next);
        }
        if self.collection_change(statements)? {
            return Ok(BodyItem::Next);
        }
        let mut statement = if self.at_keyword("let") {
            self.let_statement()?
        } else if self.at_assign_statement() {
            let mut assign = self.assign_statement()?;
            self.bind_own_reads(&mut assign, statements);
            assign
        } else if self.at_unsafe_statement() {
            self.unsafe_statement()?
        } else if self.at_keyword("while") || self.at_loop() {
            self.while_statement(statements)?
        } else if self.at_keyword("for") {
            for_loop::parse(self, statements)?;
            return Ok(BodyItem::Next);
        } else {
            if self.at(&TokenKind::RBrace) {
                return Ok(BodyItem::Value(self.body_value(
                    start,
                    statements,
                    require_return,
                )?));
            }
            if let Some(diagnostic) = self.foreign_statement() {
                return Err(diagnostic);
            }
            let value = self.expression(0)?;
            match self.scalar_statement(value, false)? {
                statement_if::IfItem::Statement(statement) => statement,
                statement_if::IfItem::Value(value) => {
                    if require_return {
                        return Err(self.required_guard_return());
                    }
                    let (_, value, end) = self.block_tail_end(Vec::new(), value)?;
                    return Ok(BodyItem::Value(block(
                        start.merge(end),
                        std::mem::take(statements),
                        value.expect("value tail"),
                    )));
                }
            }
        };
        let popped = self.popped(&mut statement);
        statements.push(statement);
        statements.extend(popped);
        Ok(BodyItem::Next)
    }

    /// The value at the end of a body.
    #[inline(never)]
    fn body_value(
        &mut self,
        start: Span,
        statements: &mut Vec<Statement>,
        require_return: bool,
    ) -> Result<Expr, Diagnostic> {
        if require_return {
            return Err(self.required_guard_return());
        }
        if self.at(&TokenKind::RBrace) {
            return Err(self.error_here("SPX-P203", "block requires a final value expression"));
        }
        if let Some(diagnostic) = self.foreign_statement() {
            return Err(diagnostic);
        }
        let value = self.expression(0)?;
        let (_, value, end) = self.block_tail_end(Vec::new(), value)?;
        Ok(block(
            start.merge(end),
            std::mem::take(statements),
            value.expect("value tail"),
        ))
    }

    /// Return the guard value and whether its missing-else continuation has
    /// already consumed the enclosing block's closing brace.
    fn return_guard(
        &mut self,
        require_return: bool,
        depth: usize,
    ) -> Result<(Expr, Option<Span>), Diagnostic> {
        let start = self.keyword("if")?.span;
        let test = self.if_test()?;
        self.return_guard_after_test(start, test, require_return, depth)
    }

    fn return_guard_after_test(
        &mut self,
        start: Span,
        test: IfTest,
        require_return: bool,
        depth: usize,
    ) -> Result<(Expr, Option<Span>), Diagnostic> {
        let branch_start = self
            .expect(&TokenKind::LBrace, "`{` before returning guard")?
            .span;
        let then_branch = self.return_body_after_open(branch_start, true, depth + 1)?;
        let (else_branch, consumed_end) = if self.at_keyword("else") {
            self.bump();
            if self.at_keyword("if") {
                {
                    let (nested, consumed_end) = self.return_guard(require_return, depth + 1)?;
                    (block(nested.span, Vec::new(), nested), consumed_end)
                }
            } else {
                let branch_start = self
                    .expect(&TokenKind::LBrace, "`{` before returning alternative")?
                    .span;
                (
                    self.return_body_after_open(branch_start, true, depth + 1)?,
                    None,
                )
            }
        } else {
            self.take(&TokenKind::Semicolon);
            // The suffix belongs exclusively to the non-returning path. Its
            // statements keep their order and lexical nesting; no AST copies.
            let suffix_start = self.current().span;
            let continuation =
                self.return_body_after_open(suffix_start, require_return, depth + 1)?;
            let end = continuation.span;
            (continuation, Some(end))
        };
        let span = start.merge(else_branch.span);
        let condition = match test {
            IfTest::Condition(condition) => condition,
            // Code after the chain would move into a match arm, whose value
            // profile is narrower; the explicit exits keep it in place.
            IfTest::Let(..) if consumed_end.is_some() => {
                return Err(self.required_guard_return());
            }
            IfTest::Let(pattern, scrutinee) => {
                let value = self.if_let_match(start, pattern, scrutinee, then_branch, else_branch);
                return Ok((value, None));
            }
        };
        Ok((
            Expr {
                kind: ExprKind::If {
                    condition: Box::new(condition),
                    then_branch: Box::new(then_branch),
                    else_branch: Box::new(else_branch),
                },
                span,
            },
            consumed_end,
        ))
    }

    pub(super) fn return_end(&mut self) -> Result<Span, Diagnostic> {
        self.skip_implied_zero();
        if !self.at(&TokenKind::RBrace) {
            return Err(self
                .error_here(
                    "SPX-P209",
                    "code after an unconditional return is unreachable",
                )
                .with_help("remove the unreachable code or put it on a non-returning guard path"));
        }
        Ok(self.bump().span)
    }

    fn required_guard_return(&self) -> Diagnostic {
        self.error_here(
            "SPX-P210",
            "a returning guard arm must end in an explicit return on every path",
        ).with_help("end every arm of this `if` with `return value;`, or test the returning case on its own first, as in `if a && b { return value; }`; keep the `return`: without it the function goes on")
    }

    /// Whether an `else` part of the chain whose first branch opens at `open`
    /// returns while that branch does not.
    fn alternative_returns(&self, open: usize) -> bool {
        let mut close = self.strings.closing(open);
        while matches!(self.tokens.get(close + 1).map(|token| &token.kind),
            Some(TokenKind::Ident(word)) if word == "else")
        {
            let Some(next) = (close + 2..self.tokens.len())
                .find(|index| self.tokens[*index].kind == TokenKind::LBrace)
            else {
                return false;
            };
            if self.return_in_block(next) {
                return true;
            }
            close = self.strings.closing(next);
        }
        false
    }

    fn return_in_block(&self, start: usize) -> bool {
        if self
            .tokens
            .get(start)
            .is_none_or(|token| token.kind != TokenKind::LBrace)
        {
            return false;
        }
        let mut depth = 0usize;
        for index in start..self.tokens.len() {
            match self.tokens[index].kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return false;
                    }
                }
                TokenKind::Eof => return false,
                _ if self.starts_return(index) => return true,
                _ => {}
            }
        }
        false
    }

    /// `return (…)`, such as a returned tuple, unless the file declares the
    /// name `return` and this could be a call of it.
    fn returns_parenthesized(&self, index: usize) -> bool {
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        matches!(kind(index), Some(TokenKind::Ident(name)) if name == "return")
            && kind(index + 1) == Some(&TokenKind::LParen)
            && index
                .checked_sub(1)
                .is_none_or(|before| kind(before) != Some(&TokenKind::Dot))
            && !self.introduces("return")
    }

    /// Preserve existing uses of the ordinary identifier `return`, including
    /// calls and arithmetic. Only formerly refused adjacent operands opt in.
    pub(super) fn starts_return(&self, index: usize) -> bool {
        if matches!(self.tokens.get(index).map(|token| &token.kind), Some(TokenKind::Ident(name)) if name == "return")
            && self
                .tokens
                .get(index + 1)
                .is_some_and(|token| token.kind == TokenKind::Minus)
        {
            return self.unary_return_statement(index);
        }
        // `return &x` is a borrow habit, unless this file names a value `return`.
        if matches!(self.tokens.get(index).map(|token| &token.kind), Some(TokenKind::Ident(name)) if name == "return")
            && self
                .tokens
                .get(index + 1)
                .is_some_and(|token| token.kind == TokenKind::Amp)
            && !self.introduces("return")
        {
            return true;
        }
        if self.returns_parenthesized(index) {
            return true;
        }
        // `return ?name` returns a typed hole. A bare `?` stays the postfix
        // operator of a value named `return`.
        if let (Some(word), Some(question), Some(name)) = (
            self.tokens.get(index),
            self.tokens.get(index + 1),
            self.tokens.get(index + 2),
        ) {
            if matches!(&word.kind, TokenKind::Ident(word) if word == "return")
                && question.kind == TokenKind::Question
                && question.span.end == name.span.start
                && matches!(&name.kind, TokenKind::Ident(name) if !matches!(name.as_str(), "as" | "with"))
            {
                return true;
            }
        }
        matches!(self.tokens.get(index).map(|token| &token.kind), Some(TokenKind::Ident(name)) if name == "return")
            && matches!(
                self.tokens.get(index + 1).map(|token| &token.kind),
                Some(
                    TokenKind::Ident(_)
                        | TokenKind::Int(_)
                        | TokenKind::IntMinMagnitude
                        | TokenKind::Int32(_)
                        | TokenKind::Uint32(_)
                        | TokenKind::Int32MinMagnitude
                        | TokenKind::Float(_)
                        | TokenKind::Char(_)
                        | TokenKind::Uint8(_)
                        | TokenKind::Usize(_)
                        | TokenKind::String(_)
                        | TokenKind::LBracket
                        | TokenKind::LBrace
                        | TokenKind::Bang
                        | TokenKind::Tilde
                )
            )
    }
}

/// What a body goes on with behind one of its items.
enum BodyItem {
    Next,
    Value(Expr),
}

/// Whether the value of `body` is an `if` or `match` that also returns. A
/// `match` over a tuple is a block with its values and the chain.
fn ends_in_returning_choice(body: &Expr) -> bool {
    let ExprKind::Block { tail, .. } = &body.kind else {
        return false;
    };
    match &tail.kind {
        ExprKind::If { .. } | ExprKind::Match { .. } => tail.contains_lexical_exit(),
        ExprKind::Block { .. } => ends_in_returning_choice(tail),
        _ => false,
    }
}

/// Whether every exit of `body` stands in a statement `if` whose other arms
/// yield nothing, or is its final `return`. An arm that yields a value, which
/// the code after the `if` would drop, keeps its refusal.
fn returns_from_statements(body: &Expr) -> bool {
    let ExprKind::Block { statements, tail } = &body.kind else {
        return false;
    };
    let mut found = false;
    for statement in statements {
        match statement {
            Statement::Let {
                syntax: LetSyntax::StatementIf(_) | LetSyntax::ExpressionStatement,
                value,
                ..
            } if value.contains_lexical_exit() => {
                if !crate::source_verify::guard_completion(value, 0) {
                    return false;
                }
                found = true;
            }
            _ => {}
        }
    }
    found && (matches!(tail.kind, ExprKind::LexicalExit { .. }) || !tail.contains_lexical_exit())
}

fn block(span: Span, statements: Vec<Statement>, tail: Expr) -> Expr {
    Expr {
        kind: ExprKind::Block {
            statements,
            tail: Box::new(tail),
        },
        span,
    }
}
