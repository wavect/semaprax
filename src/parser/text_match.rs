//! `match` over text literals: parse-level spelling of a chain of `if value ==
//! "text"` comparisons. A `str` is compared with `str"text"`, and nothing is
//! copied.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, MatchMode, Span, Statement};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::for_loop::binary;
use super::lazy_run::join;
use super::Parser;

const LAST_ARM_HELP: &str = "end a `match` over text with `_ => value,`";

/// Up to this many arms or alternatives stay a plain chain. More are split in
/// halves, so a flat `match` never nests in proportion to its length.
const CHAIN: usize = 32;

/// Splitting repeats comparisons, and checking a function costs more than
/// proportionally to the comparisons in it.
const MAX_TEXTS: usize = 256;

/// The name that every comparison reads.
#[derive(Clone, Copy)]
struct Matched<'a> {
    name: &'a str,
    /// It certainly is a `str`.
    view: bool,
}

/// One comparison arm.
struct TextArm {
    start: Span,
    texts: Vec<(String, Span)>,
    guard: Option<Expr>,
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
        let view = self.is_str_text(&scrutinee);
        let (name, binding) = match &scrutinee.kind {
            ExprKind::Var(name) => (name.clone(), None),
            _ => (self.discard_name(), Some(scrutinee.span)),
        };
        let mut arms = Vec::new();
        let mut count = 0;
        let mut seen = std::collections::BTreeSet::new();
        while !self.at_wildcard() {
            let arm_start = self.current().span;
            let mut spelled = Vec::new();
            loop {
                let token = self.current().clone();
                let TokenKind::String(text) = token.kind else {
                    return Err(self
                        .error_here("SPX-P206", "a `match` over text literals admits only text literals and a final `_`")
                        .with_help(LAST_ARM_HELP));
                };
                self.bump();
                count += 1;
                if count > MAX_TEXTS {
                    return Err(Diagnostic::error(
                        "SPX-P207",
                        format!("a `match` compares at most {MAX_TEXTS} text literals"),
                        token.span,
                    )
                    .at_path(&self.path)
                    .with_help("split the `match` into named helper functions"));
                }
                spelled.push((text, token.span));
                if !self.take(&TokenKind::Pipe) {
                    break;
                }
            }
            let guard = if self.at_keyword("if") {
                self.bump();
                Some(self.expression(0)?)
            } else {
                None
            };
            for (text, span) in &spelled {
                if seen.contains(text) {
                    return Err(Diagnostic::error(
                        "SPX-P206",
                        format!("the text {text:?} is already matched above"),
                        *span,
                    )
                    .at_path(&self.path));
                }
                if guard.is_none() {
                    seen.insert(text.clone());
                }
            }
            let value = self.text_arm_value(&mut arm_value)?;
            arms.push(TextArm {
                start: arm_start,
                texts: spelled,
                guard,
                value,
            });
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
        let split = arms.iter().all(|arm| arm.guard.is_none());
        self.raise(
            2 * if split {
                arms.len().min(CHAIN)
            } else {
                arms.len()
            },
        )?;
        let chain = select(Matched { name: &name, view }, arms, last);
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
        self.arm_comma(Some(&value))?;
        Ok(match value.kind {
            ExprKind::Block { .. } => value,
            _ => block(Vec::new(), value),
        })
    }
}

/// The first arm that matches, else `last`. A guard must run at most once, so
/// only arms without guards are split.
fn select(matched: Matched<'_>, mut arms: Vec<TextArm>, last: Expr) -> Expr {
    if arms.len() <= CHAIN || arms.iter().any(|arm| arm.guard.is_some()) {
        return arms.into_iter().rev().fold(last, |chain, arm| {
            let mut condition = any_of(matched, &arm.texts);
            if let Some(guard) = arm.guard {
                condition = binary(BinaryOp::And, condition, guard);
            }
            condition.span = arm.start.merge(condition.span);
            choose(condition, arm.value, chain)
        });
    }
    let rest = arms.split_off(arms.len() / 2);
    let texts: Vec<_> = arms.iter().flat_map(|arm| arm.texts.clone()).collect();
    // The condition already holds, so the first half needs no last test.
    let final_arm = arms.pop().expect("half of a long chain");
    choose(
        any_of(matched, &texts),
        select(matched, arms, final_arm.value),
        select(matched, rest, last),
    )
}

/// `name == text || …`
fn any_of(matched: Matched<'_>, texts: &[(String, Span)]) -> Expr {
    let terms = texts.iter().map(|(text, span)| {
        let side = |kind| Expr { kind, span: *span };
        let value = side(ExprKind::Var(matched.name.to_owned()));
        let literal = if matched.view {
            ExprKind::BorrowedUtf8Literal
        } else {
            ExprKind::String
        };
        let equal = binary(BinaryOp::Eq, value, side(literal(text.clone())));
        (equal, 0)
    });
    join(terms.collect(), BinaryOp::Or, CHAIN).0
}

fn choose(condition: Expr, then_branch: Expr, else_branch: Expr) -> Expr {
    let nested = Expr {
        span: condition.span.merge(else_branch.span),
        kind: ExprKind::If {
            condition: Box::new(condition),
            then_branch: Box::new(then_branch),
            else_branch: Box::new(else_branch),
        },
    };
    block(Vec::new(), nested)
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
