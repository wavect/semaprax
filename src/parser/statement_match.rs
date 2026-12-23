//! Statement `match`: a `match` that begins a block item and has an arm
//! without a value, `Some(n) => { total += n; },`, `Some(n) => total += n,`
//! or `None => (),`.
//!
//! This is parse-level sugar for the discarded value `match` agents had to
//! spell by hand, `match o { Some(n) => { total = total + n; 0 }, None => 0, };`.
//! An arm that ends without a value yields the `i64` `0`; an assignment arm is
//! the block holding that assignment; `()` is `0`. An arm of the same `match`
//! that does end with a value keeps an integer literal or a lexical exit and
//! otherwise discards the value as the expression statement `{ value; 0 }`, so
//! arms never disagree on the discarded type. The `;` after the closing `}` is
//! optional. Canonical text is the explicit value `match` followed by `;`,
//! which parses back to the same normalized program: resolution, exhaustiveness,
//! both verifiers, cleanup plans, the semantic graph, the interpreter, and
//! native and Wasm code see exactly the `match` they already admit.
//!
//! A `match` in which every arm ends with a value is untouched, wherever it
//! stands, and a `match` that is not a block item keeps `SPX-P203` and
//! `SPX-P201` for such arms: no input that parsed before changes meaning.
//!
//! Hidden names are minted in source order, the order the canonical text mints
//! them in. Whether a value arm is discarded must therefore be known when it is
//! parsed: the arms are scanned first for one that is an assignment, `()`, `{}`
//! or a block ending in `;`. A block arm that ends in a statement `if`, a loop
//! or another statement `match` is found only by parsing it, so a value arm
//! written before it is refused with the block spelling that settles it.

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::Parser;

const VALUE_HELP: &str = "a `match` with an arm that ends without a value is a statement: it yields nothing. Give every arm a value, `Some(n) => { total += n; total },`, or end the block with a value after the `match`";
const TEXT_HELP: &str = "a `match` on string literals needs a value in every arm; for arms that only act, write `if name == \"a\" { ... } else if name == \"b\" { ... } else { ... }`";
const EARLIER_VALUE_HELP: &str = "an earlier arm of this `match` yields a value and this arm yields none; write the earlier arm as a block that ends in `;`, as in `Some(n) => { record(n); },`";

/// What a block knows about the `match` item it is parsing.
#[derive(Default)]
pub(super) struct StatementMatch {
    /// The `match` keyword that begins the block item being parsed.
    at: Option<usize>,
    /// The token after a `match` that has an arm without a value.
    unit_end: Option<usize>,
    /// The assignment being parsed is a match arm and ends at its `,`.
    arm_assignment: bool,
}

/// The arms of one `match` that begins a block item.
#[derive(Default)]
pub(super) struct Arms {
    scanned: bool,
    /// An arm without a value exists, so value arms are discarded.
    statement: bool,
    /// The first value arm that was kept before any valueless arm was known.
    valued: Option<Span>,
}

impl Parser {
    /// Before a block item is parsed as an expression.
    pub(super) fn mark_statement_match(&mut self) {
        self.statement_match.at = self.at_keyword("match").then_some(self.cursor);
        self.statement_match.unit_end = None;
    }

    /// `match` as an expression atom; its keyword was just consumed.
    pub(super) fn match_atom(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        if self.statement_match.at.take() != Some(self.cursor - 1) {
            return self.match_expression(start);
        }
        let mut arms = Arms::default();
        let value =
            self.match_expression_with_arm(start, |parser| parser.statement_arm(&mut arms))?;
        self.close_statement_match(&arms);
        Ok(value)
    }

    /// Before the arms of a `match` item that another route parses.
    pub(super) fn open_statement_match(&mut self) {
        self.statement_match.at = None;
        self.statement_match.unit_end = None;
    }

    /// After the closing `}` of a `match` item.
    pub(super) fn close_statement_match(&mut self, arms: &Arms) {
        self.statement_match.unit_end = arms.statement.then_some(self.cursor);
    }

    /// The `match` item just parsed as the statement it is, when it has an arm
    /// without a value and no `;`; otherwise the value, for the ordinary route.
    pub(super) fn unit_match_statement(
        &mut self,
        value: Expr,
        optional_tail: bool,
    ) -> Result<Result<Statement, Expr>, Diagnostic> {
        self.statement_match.at = None;
        let Some(end) = self.statement_match.unit_end.take() else {
            return Ok(Err(value));
        };
        if end != self.cursor {
            return Err(Diagnostic::error(
                "SPX-P203",
                "block requires a final value expression",
                value.span,
            )
            .at_path(&self.path)
            .with_help(VALUE_HELP));
        }
        if !matches!(value.kind, ExprKind::Match { .. }) {
            // A `match` on string literals is an `if` chain, which has its own
            // statement form.
            return Err(Diagnostic::error(
                "SPX-P203",
                "block requires a final value expression",
                value.span,
            )
            .at_path(&self.path)
            .with_help(TEXT_HELP));
        }
        if self.at(&TokenKind::Semicolon) {
            return Ok(Err(value));
        }
        if (self.at(&TokenKind::RBrace) && !optional_tail) || self.at(&TokenKind::Eof) {
            return Err(self
                .error_here("SPX-P203", "block requires a final value expression")
                .with_help(VALUE_HELP));
        }
        let start = value.span;
        Ok(Ok(self.discard(
            start,
            value,
            None,
            LetSyntax::ExpressionStatement,
        )))
    }

    /// The `;` that ends an assignment, or nothing before the `,` of an arm.
    pub(super) fn assignment_end(&mut self) -> Result<Span, Diagnostic> {
        if std::mem::take(&mut self.statement_match.arm_assignment) && self.at(&TokenKind::Comma) {
            return Ok(self.previous_span());
        }
        Ok(self
            .expect(&TokenKind::Semicolon, "`;` after assignment")?
            .span)
    }

    /// The value of one arm of a `match` that begins a block item.
    pub(super) fn statement_arm(&mut self, arms: &mut Arms) -> Result<Expr, Diagnostic> {
        if !arms.scanned {
            arms.scanned = true;
            arms.statement = self.valueless_arm_follows();
        }
        if self.at_unit_literal(self.cursor) {
            let open = self.bump().span;
            let span = open.merge(self.bump().span);
            self.valueless_arm(arms)?;
            return Ok(Expr {
                kind: ExprKind::Int(0),
                span,
            });
        }
        if self.at_assign_statement() {
            let start = self.current().span;
            let mut statements = Vec::new();
            self.statement_match.arm_assignment = true;
            let assign = self.assign_statement();
            self.statement_match.arm_assignment = false;
            let mut assign = assign?;
            self.bind_own_reads(&mut assign, &mut statements);
            statements.push(assign);
            self.valueless_arm(arms)?;
            let span = start.merge(self.previous_span());
            return Ok(block(statements, zero(span), span));
        }
        if !self.at(&TokenKind::LBrace) {
            let value = self.expression(0)?;
            return self.value_arm(value, arms);
        }
        // The ordinary expression route, with a block that may end without a
        // value.
        let outer = std::mem::take(&mut self.levels.height);
        let value = self.arm_block(arms);
        self.levels.height = self.levels.height.max(outer);
        match value? {
            (value, true) => self.value_arm(value, arms),
            (value, false) => Ok(value),
        }
    }

    /// A block arm, and whether it ends with a value; then its continuation
    /// was parsed as well.
    fn arm_block(&mut self, arms: &mut Arms) -> Result<(Expr, bool), Diagnostic> {
        let start = self.bump().span;
        let (statements, tail, end) = self.block_contents(true)?;
        let span = start.merge(end);
        let Some(tail) = tail else {
            self.valueless_arm(arms)?;
            return Ok((block(statements, zero(span), span), false));
        };
        let value = self.postfix(block(statements, tail, span), true)?;
        Ok((self.binary_continuation(value, 0, true)?, true))
    }

    fn valueless_arm(&mut self, arms: &mut Arms) -> Result<(), Diagnostic> {
        if !arms.statement {
            if arms.valued.is_some() {
                return Err(self
                    .error_previous("SPX-P203", "block requires a final value expression")
                    .with_help(EARLIER_VALUE_HELP));
            }
            arms.statement = true;
        }
        Ok(())
    }

    /// An arm that ends with a value: kept in a value `match`, discarded in a
    /// statement `match` unless it is an integer literal or never completes.
    fn value_arm(&mut self, value: Expr, arms: &mut Arms) -> Result<Expr, Diagnostic> {
        let retained = |value: &Expr| {
            matches!(value.kind, ExprKind::Int(_)) || crate::ast::has_no_normal_completion(value)
        };
        if retained(&value) || matches!(&value.kind, ExprKind::Block { tail, .. } if retained(&**tail))
        {
            return Ok(value);
        }
        if !arms.statement {
            arms.valued.get_or_insert(value.span);
            return Ok(value);
        }
        let span = value.span;
        let statement = match self.push_statement(value, span) {
            Ok(push) => push,
            Err(value) => match self.map_update_statement(value, span)? {
                Ok(update) => update,
                Err(value) => self.discard(span, value, None, LetSyntax::ExpressionStatement),
            },
        };
        Ok(block(vec![statement], zero(span), span))
    }

    fn at_unit_literal(&self, index: usize) -> bool {
        let kind = |offset: usize| self.tokens.get(index + offset).map(|token| &token.kind);
        kind(0) == Some(&TokenKind::LParen)
            && kind(1) == Some(&TokenKind::RParen)
            && kind(2) == Some(&TokenKind::Comma)
    }

    /// Whether an arm from the cursor on, which stands after the first `=>`,
    /// is an assignment, `()`, `{}` or a block that ends in `;` without
    /// leaving the function or loop.
    fn valueless_arm_follows(&mut self) -> bool {
        let first = self.cursor;
        let mut index = first;
        let mut depth = 0usize;
        let mut arm = true;
        let mut found = false;
        while index < self.tokens.len() {
            if arm && depth == 0 {
                self.cursor = index;
                if self.at_unit_literal(index)
                    || self.at_assign_statement()
                    || self.valueless_block_at(index)
                {
                    found = true;
                    break;
                }
            }
            arm = false;
            match self.tokens[index].kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                TokenKind::FatArrow => arm = depth == 0,
                TokenKind::Eof => break,
                _ => {}
            }
            index += 1;
        }
        self.cursor = first;
        found
    }

    /// Whether the `{` at `open` begins a block arm that is empty or whose
    /// last statement ends in `;` and is no `return`, `break` or `continue`.
    fn valueless_block_at(&self, open: usize) -> bool {
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        if kind(open) != Some(&TokenKind::LBrace) {
            return false;
        }
        let mut depth = 0usize;
        let mut close = open;
        loop {
            match kind(close) {
                Some(TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace) => depth += 1,
                Some(TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                None | Some(TokenKind::Eof) => return false,
                Some(_) => {}
            }
            close += 1;
        }
        if kind(close) != Some(&TokenKind::RBrace) || kind(close + 1) != Some(&TokenKind::Comma) {
            return false;
        }
        if close == open + 1 {
            return true;
        }
        if kind(close - 1) != Some(&TokenKind::Semicolon) {
            return false;
        }
        // The last statement, read backwards from its `;`.
        let mut depth = 0usize;
        let mut index = close - 2;
        while index > open {
            match &self.tokens[index].kind {
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth += 1,
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                TokenKind::Semicolon if depth == 0 => break,
                TokenKind::Ident(word)
                    if depth == 0 && matches!(word.as_str(), "return" | "break" | "continue") =>
                {
                    return false;
                }
                _ => {}
            }
            index -= 1;
        }
        true
    }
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

/// The `0` a valueless arm yields, placed at the arm's last byte.
fn zero(arm: Span) -> Expr {
    super::statement_if::zero_at_end(arm)
}
