//! `if let`, integer range patterns, and `loop`: parse-level spellings of
//! `match`, a guarded binding, and `while true`.

use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern, PatternLiteral, Span,
    Statement, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::for_loop::binary;
use super::Parser;

/// An `if let` chain and whether some branch omitted its final value.
struct IfLet {
    value: Expr,
    valueless: bool,
    /// Some branch ends with a value.
    discards: bool,
}

impl Parser {
    /// `loop {`: `loop` stays an ordinary identifier everywhere else.
    pub(super) fn at_loop(&self) -> bool {
        self.at_keyword("loop") && self.next_is(&TokenKind::LBrace)
    }

    pub(super) fn at_if_let(&self) -> bool {
        self.at_keyword("if")
            && matches!(
                self.tokens.get(self.cursor + 1).map(|token| &token.kind),
                Some(TokenKind::Ident(word)) if word == "let"
            )
    }

    fn next_is(&self, kind: &TokenKind) -> bool {
        self.tokens
            .get(self.cursor + 1)
            .is_some_and(|token| token.kind == *kind)
    }

    /// `loop { body }` is `while true { body }`.
    pub(super) fn loop_statement(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.bump().span;
        let body = self.loop_body("`loop` body")?;
        let span = start.merge(body.span);
        Ok(Statement::While {
            condition: Box::new(Expr {
                kind: ExprKind::Bool(true),
                span: start,
            }),
            body: Box::new(body),
            span,
        })
    }

    /// `a..=b` or `a..b` after the literal `first`: a fresh binding and the
    /// guard that bounds it. Any other pattern passes through.
    pub(super) fn range_pattern(
        &mut self,
        first: MatchPattern,
    ) -> Result<(MatchPattern, Option<Expr>), Diagnostic> {
        let MatchPattern::Literal { value: low, span } = &first else {
            return Ok((first, None));
        };
        if !self.at_range_dots() {
            return Ok((first, None));
        }
        let (low, low_span) = (low.clone(), *span);
        self.bump();
        self.bump();
        let inclusive = self.take(&TokenKind::Eq);
        let last = self.match_pattern_atom()?;
        let span = low_span.merge(last.span());
        let refuse =
            |message: &str| Err(Diagnostic::error("SPX-P206", message, span).at_path(&self.path));
        let MatchPattern::Literal { value: high, .. } = &last else {
            return refuse("a range pattern ends with an integer literal");
        };
        let ordered = match (&low, high) {
            (PatternLiteral::Int(low), PatternLiteral::Int(high)) => low.cmp(high),
            (PatternLiteral::Int32(low), PatternLiteral::Int32(high)) => low.cmp(high),
            (PatternLiteral::Uint8(low), PatternLiteral::Uint8(high)) => low.cmp(high),
            (PatternLiteral::Usize(low), PatternLiteral::Usize(high)) => low.cmp(high),
            _ => return refuse("range pattern bounds are integer literals of one type"),
        };
        if ordered.is_gt() || (ordered.is_eq() && !inclusive) {
            return refuse("the range pattern matches no value");
        }
        // Expressions spell a negative value as a negation, except the minimum.
        let bound = |value: &PatternLiteral, span| {
            let (kind, negative) = match *value {
                PatternLiteral::Int(value) if value < 0 && value != i64::MIN => {
                    (ExprKind::Int(-value), true)
                }
                PatternLiteral::Int32(value) if value < 0 && value != i32::MIN => {
                    (ExprKind::Int32(-value), true)
                }
                PatternLiteral::Int(value) => (ExprKind::Int(value), false),
                PatternLiteral::Int32(value) => (ExprKind::Int32(value), false),
                PatternLiteral::Uint8(value) => (ExprKind::Uint8(value), false),
                PatternLiteral::Usize(value) => (ExprKind::Usize(value), false),
                _ => unreachable!("range bounds were checked as integers"),
            };
            let literal = Expr { kind, span };
            if !negative {
                return literal;
            }
            Expr {
                kind: ExprKind::Unary {
                    op: UnaryOp::Neg,
                    value: Box::new(literal),
                },
                span,
            }
        };
        let (low, high) = (bound(&low, low_span), bound(high, last.span()));
        let name = self.discard_name();
        let value = |span| Expr {
            kind: ExprKind::Var(name.clone()),
            span,
        };
        let upper = if inclusive {
            BinaryOp::Le
        } else {
            BinaryOp::Lt
        };
        let guard = binary(
            BinaryOp::And,
            binary(BinaryOp::Ge, value(low.span), low),
            binary(upper, value(high.span), high),
        );
        Ok((MatchPattern::Binding { name, span }, Some(guard)))
    }

    /// `if let` where a value is required.
    pub(super) fn if_let_expression(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        let parsed = self.if_let(start)?;
        if parsed.valueless {
            return Err(self.if_let_needs_value(parsed.value.span));
        }
        Ok(parsed.value)
    }

    /// `if let` as a block item: the block's final value when `}` follows and
    /// every branch has one, otherwise a statement whose value is discarded.
    pub(super) fn if_let_item(
        &mut self,
        optional_tail: bool,
    ) -> Result<Result<Statement, Expr>, Diagnostic> {
        let start = self.keyword("if")?.span;
        let IfLet {
            mut value,
            valueless,
            discards,
        } = self.if_let(start)?;
        let before = self.cursor;
        if !valueless {
            value = self.postfix(value, true)?;
            value = self.binary_continuation(value, 0, true)?;
        }
        let ends = self.at(&TokenKind::RBrace);
        if ends && !valueless && !optional_tail {
            return Ok(Err(value));
        }
        if ends && !optional_tail {
            return Err(self.if_let_needs_value(value.span));
        }
        if self.cursor != before && !ends {
            self.expect(&TokenKind::Semicolon, "`;` after expression")?;
        } else {
            self.final_discard(discards)?;
            self.take(&TokenKind::Semicolon);
        }
        let span = value.span;
        Ok(Ok(Statement::Let {
            syntax: LetSyntax::Authored,
            name: self.discard_name(),
            name_span: start,
            mutable: false,
            declared: None,
            value,
            span,
        }))
    }

    fn if_let_needs_value(&self, span: Span) -> Diagnostic {
        Diagnostic::error("SPX-P203", "block requires a final value expression", span)
            .at_path(&self.path)
            .with_help("end every `if let` branch with a value, or add the result after it")
    }

    fn if_let(&mut self, start: Span) -> Result<IfLet, Diagnostic> {
        self.keyword("let")?;
        let pattern = self.match_pattern()?;
        self.expect(&TokenKind::Eq, "`=` after `if let` pattern")?;
        let scrutinee = self.expression_with_record_literals(0, false)?;
        let (then, mut valueless, mut discards) = self.if_let_branch("`if let` value")?;
        let otherwise = if !self.at_keyword("else") {
            valueless = true;
            Expr {
                kind: ExprKind::Block {
                    statements: Vec::new(),
                    tail: Box::new(Expr {
                        kind: ExprKind::Int(0),
                        span: then.span,
                    }),
                },
                span: then.span,
            }
        } else {
            self.bump();
            if self.at_if_let() {
                let nested_start = self.bump().span;
                let nested = self.if_let(nested_start)?;
                valueless |= nested.valueless;
                discards |= nested.discards;
                nested.value
            } else if self.at_keyword("if") {
                let nested_start = self.bump().span;
                discards = true;
                self.if_expression(nested_start)?
            } else {
                let (branch, omitted, value) = self.if_let_branch("`else`")?;
                valueless |= omitted;
                discards |= value;
                branch
            }
        };
        let end = otherwise.span;
        let pattern = self.bare_none(pattern);
        let arm = |pattern: MatchPattern, value: Expr| MatchArm {
            span: pattern.span().merge(value.span),
            pattern,
            guard: None,
            value,
        };
        Ok(IfLet {
            value: Expr {
                kind: ExprKind::Match {
                    mode: MatchMode::Value,
                    scrutinee: Box::new(scrutinee),
                    arms: vec![
                        arm(pattern, then),
                        arm(MatchPattern::Wildcard { span: end }, otherwise),
                    ],
                },
                span: start.merge(end),
            },
            valueless,
            discards,
        })
    }

    /// A branch block, whether its final value was missing and became `0`, and
    /// whether it ended with a value.
    fn if_let_branch(&mut self, description: &str) -> Result<(Expr, bool, bool), Diagnostic> {
        let start = self
            .expect(&TokenKind::LBrace, &format!("`{{` after {description}"))?
            .span;
        let (statements, tail, end) = self.block_contents(true)?;
        let omitted = tail.is_none();
        let value = self.ends_with_value(tail.as_ref());
        let tail = tail.unwrap_or(Expr {
            kind: ExprKind::Int(0),
            span: end,
        });
        Ok((
            Expr {
                kind: ExprKind::Block {
                    statements,
                    tail: Box::new(tail),
                },
                span: start.merge(end),
            },
            omitted,
            value,
        ))
    }
}
