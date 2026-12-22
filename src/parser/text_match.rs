//! `match` over text literals: parse-level spelling of a chain of `if value ==
//! "text"` comparisons.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, MatchMode, Span, Statement};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::for_loop::binary;
use super::Parser;

const LAST_ARM_HELP: &str = "end a `match` over text with `_ => value,`";

/// One comparison arm: its condition and value.
struct TextArm {
    condition: Expr,
    value: Expr,
}

impl Parser {
    /// Whether the first arm after `{` is a text literal.
    pub(super) fn at_text_arm(&self) -> bool {
        matches!(self.current().kind, TokenKind::String(_))
    }

    fn at_wildcard(&self) -> bool {
        matches!(&self.current().kind, TokenKind::Ident(word) if word == "_")
    }

    /// The arms after `{`. A scrutinee other than a name is evaluated once into
    /// a fresh binding.
    pub(super) fn text_match(
        &mut self,
        start: Span,
        mode: MatchMode,
        scrutinee: Expr,
        mut arm_value: impl FnMut(&mut Self) -> Result<Expr, Diagnostic>,
    ) -> Result<Expr, Diagnostic> {
        if mode != MatchMode::Value {
            return Err(self.error_here(
                "SPX-P206",
                "a `match` over text literals takes a plain value",
            ));
        }
        let (name, binding) = match &scrutinee.kind {
            ExprKind::Var(name) => (name.clone(), None),
            _ => (self.discard_name(), Some(scrutinee.span)),
        };
        let mut arms = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        while !self.at_wildcard() {
            let arm_start = self.current().span;
            let mut condition: Option<Expr> = None;
            let mut spelled = Vec::new();
            loop {
                let token = self.current().clone();
                let TokenKind::String(text) = token.kind else {
                    return Err(self
                        .error_here("SPX-P206", "a `match` over text literals admits only text literals and a final `_`")
                        .with_help(LAST_ARM_HELP));
                };
                self.bump();
                let equal = binary(
                    BinaryOp::Eq,
                    Expr {
                        kind: ExprKind::Var(name.clone()),
                        span: token.span,
                    },
                    Expr {
                        kind: ExprKind::String(text.clone()),
                        span: token.span,
                    },
                );
                spelled.push((text, token.span));
                condition = Some(match condition {
                    Some(condition) => binary(BinaryOp::Or, condition, equal),
                    None => equal,
                });
                if !self.take(&TokenKind::Pipe) {
                    break;
                }
            }
            let mut condition = condition.expect("an arm has one literal");
            let guarded = self.at_keyword("if");
            if guarded {
                self.bump();
                condition = binary(BinaryOp::And, condition, self.expression(0)?);
            }
            for (text, span) in spelled {
                if seen.contains(&text) {
                    return Err(Diagnostic::error(
                        "SPX-P206",
                        format!("the text {text:?} is already matched above"),
                        span,
                    )
                    .at_path(&self.path));
                }
                if !guarded {
                    seen.insert(text);
                }
            }
            let value = self.text_arm_value(&mut arm_value)?;
            condition.span = arm_start.merge(condition.span);
            arms.push(TextArm { condition, value });
        }
        self.bump();
        if self.at_keyword("if") {
            return Err(self
                .error_here("SPX-P206", "the final `_` arm takes no guard")
                .with_help(LAST_ARM_HELP));
        }
        let last = self.text_arm_value(&mut arm_value)?;
        let end = self
            .expect(&TokenKind::RBrace, "`}` after the final `_` arm")?
            .span;
        let span = start.merge(end);
        let mut chain = last;
        for arm in arms.into_iter().rev() {
            let nested = Expr {
                span: arm.condition.span.merge(chain.span),
                kind: ExprKind::If {
                    condition: Box::new(arm.condition),
                    then_branch: Box::new(arm.value),
                    else_branch: Box::new(chain),
                },
            };
            chain = block(Vec::new(), nested);
        }
        let ExprKind::Block { tail, .. } = chain.kind else {
            unreachable!("every link is a block");
        };
        let value = Expr { span, ..*tail };
        let Some(name_span) = binding else {
            return Ok(value);
        };
        let statement = Statement::Let {
            syntax: LetSyntax::Authored,
            name,
            name_span,
            mutable: false,
            declared: None,
            value: scrutinee,
            span: name_span,
        };
        Ok(Expr {
            span,
            ..block(vec![statement], value)
        })
    }

    fn text_arm_value(
        &mut self,
        arm_value: &mut impl FnMut(&mut Self) -> Result<Expr, Diagnostic>,
    ) -> Result<Expr, Diagnostic> {
        self.expect(&TokenKind::FatArrow, "`=>` after match pattern")?;
        let value = arm_value(self)?;
        self.expect(&TokenKind::Comma, "`,` after match arm")?;
        Ok(match value.kind {
            ExprKind::Block { .. } => value,
            _ => block(Vec::new(), value),
        })
    }
}

fn block(statements: Vec<Statement>, tail: Expr) -> Expr {
    Expr {
        span: tail.span,
        kind: ExprKind::Block {
            statements,
            tail: Box::new(tail),
        },
    }
}
