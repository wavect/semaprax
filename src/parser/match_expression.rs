//! `match scrutinee { pattern => value, … }` and its arms, split out of
//! `parser.rs` so the grammar root stays under its module-size budget.

use crate::ast::{BinaryOp, Expr, ExprKind, MatchArm, MatchMode, Span};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::tuple_match::patterns::{guarded_arms, nested_arms};
use super::{for_loop, Parser};

impl Parser {
    pub(super) fn match_expression(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        self.match_expression_with_arm(start, |parser| {
            let value = parser.expression(0)?;
            Ok(parser.popped_arm(value))
        })
    }

    pub(super) fn match_expression_with_arm(
        &mut self,
        start: Span,
        mut arm_value: impl FnMut(&mut Self) -> Result<Expr, Diagnostic>,
    ) -> Result<Expr, Diagnostic> {
        if self.at_tuple_match() {
            return self.tuple_match(start, arm_value);
        }
        let mode = self.contextual_match_mode()?;
        let mut scrutinee = self.expression_with_record_literals(0, false)?;
        self.expect(&TokenKind::LBrace, "`{` before match arms")?;
        if self.at_text_arm() {
            return self.text_match(start, mode, scrutinee, arm_value);
        }
        if self.in_function_body
            && (nested_arms(&self.tokens, &self.generic_closes, self.cursor)
                || guarded_arms(&self.tokens, &self.generic_closes, self.cursor)
                    && self.owned_text_value(&scrutinee))
        {
            return self.nested_match(start, mode, scrutinee, arm_value);
        }
        let released = mode == MatchMode::Value && self.release_taken(&scrutinee);
        let mut arms = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at(&TokenKind::Eof) {
                return Err(self.error_here("SPX-P205", "expected `}` after match arms"));
            }
            let pattern = self.match_pattern()?;
            let texts = self.node_texts(&pattern);
            let from = self.cursor;
            self.strings.lend(&texts, from);
            let mut scalars = self.case_scalars(&pattern, mode);
            // A text of a node is lent above.
            scalars.retain(|(name, _)| !texts.contains(name));
            let until = self.strings.closing(from);
            for (name, ty) in &scalars {
                self.strings.learn(name, from, until, ty.clone());
            }
            let (pattern, range) = self.range_pattern(pattern)?;
            // Refutable Match v1: `pattern if guard => value`. The guard
            // expression ends at `=>` because no operator consumes FatArrow.
            let guard = if self.at_keyword("if") {
                self.bump();
                let guard = self.expression(0)?;
                Some(Box::new(match range {
                    Some(range) => for_loop::binary(BinaryOp::And, range, guard),
                    None => guard,
                }))
            } else {
                range.map(Box::new)
            };
            if let Some(diagnostic) = self.call_pattern(&pattern) {
                return Err(diagnostic);
            }
            self.expect(&TokenKind::FatArrow, "`=>` after match pattern")?;
            self.declare_popped(&pattern, &scrutinee);
            let value = arm_value(self).map_err(Self::match_arm_help)?;
            for text in texts.iter().chain(scalars.iter().map(|(name, _)| name)) {
                self.strings.end_scope(text, from, self.cursor);
            }
            let pattern_end = guard
                .as_ref()
                .map_or(pattern.span(), |guard| pattern.span().merge(guard.span));
            let arm_span = pattern_end.merge(value.span);
            arms.push(MatchArm {
                pattern,
                guard,
                value,
                span: arm_span,
            });
            self.arm_comma(arms.last().map(|arm| &arm.value))?;
        }
        self.settle_none_arms(&mut arms);
        let end = self.current().span;
        if mode == MatchMode::Value {
            if let Some(value) = self.popped_match(&scrutinee, &mut arms, start.merge(end)) {
                self.bump();
                return Ok(value);
            }
        }
        if released {
            self.name_taken(&mut scrutinee);
        }
        let mode = self.settle_match_mode(mode, &scrutinee, &mut arms);
        self.expect(&TokenKind::RBrace, "`}` after match arms")?;
        Ok(Expr {
            kind: ExprKind::Match {
                mode,
                scrutinee: Box::new(scrutinee),
                arms,
            },
            span: start.merge(end),
        })
    }
}
