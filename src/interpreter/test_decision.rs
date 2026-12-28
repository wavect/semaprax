//! What decided a failing test's result: the condition whose branch ended the
//! test function, and both sides of its deciding comparison.
//!
//! Only the outermost frame of an observed evaluation is recorded, and only an
//! `if` that ends the function: one in tail position whose branch is a literal
//! result, or one left by `return`. The record is data for human reports. It
//! changes no value, step count, status or cleanup.

use std::cell::RefCell;
use std::collections::BTreeSet;

use super::{failure_detail::value_text, Flow, Value};
use crate::ast::{BinaryOp, LexicalExitKind, Span, UnaryOp};
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedFunction};

/// The most bytes of one string operand that a report shows.
const MAX_STRING_BYTES: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestDecision {
    /// From the statement's first token up to its first branch.
    pub header: Span,
    pub value: bool,
    pub comparison: Option<TestComparison>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestComparison {
    pub span: Span,
    /// Whether it is the whole condition, apart from `!`.
    pub whole: bool,
    /// The rendered operands, left then right.
    pub left: String,
    pub right: String,
}

#[derive(Default)]
struct Observer {
    /// Addresses of the `if` expressions that can produce the result.
    tails: BTreeSet<usize>,
    /// Whether an outermost-frame condition is being evaluated.
    watching: bool,
    last: Option<(usize, TestComparison)>,
    decision: Option<TestDecision>,
    returned: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<Observer>> = const { RefCell::new(None) };
}

fn address(expression: &ResolvedExpr) -> usize {
    std::ptr::from_ref(expression) as usize
}

fn with<T>(run: impl FnOnce(&mut Observer) -> T) -> Option<T> {
    ACTIVE.with(|active| active.borrow_mut().as_mut().map(run))
}

pub(super) fn is_active() -> bool {
    ACTIVE.with(|active| active.borrow().is_some())
}

/// Observe the next evaluation of `function` on this thread.
pub(super) fn begin(function: &ResolvedFunction) {
    let mut observer = Observer::default();
    let mut pending = vec![&function.body];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ResolvedExprKind::Block { tail, .. } => pending.push(tail),
            ResolvedExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                observer.tails.insert(address(expression));
                pending.extend([then_branch.as_ref(), else_branch.as_ref()]);
            }
            ResolvedExprKind::Match { arms, .. } => {
                pending.extend(arms.iter().map(|arm| &arm.value));
            }
            _ => {}
        }
    }
    ACTIVE.with(|active| *active.borrow_mut() = Some(observer));
}

/// Stop observing. A passing or interrupted evaluation has no decision.
pub(super) fn finish(outcome: &Result<Value, Flow>) -> Option<TestDecision> {
    let observer = ACTIVE.with(|active| active.borrow_mut().take())?;
    match outcome {
        Ok(Value::Int(value)) if *value != 0 => observer.decision,
        _ => None,
    }
}

pub(super) fn begin_condition(depth: usize) {
    if depth == 0 {
        with(|observer| {
            observer.watching = true;
            observer.last = None;
        });
    }
}

/// The right operand of `&&` or `||` decides once it is evaluated.
pub(super) fn begin_right_operand(depth: usize) {
    if depth == 0 {
        with(|observer| observer.last = None);
    }
}

pub(super) fn compared(
    expression: &ResolvedExpr,
    op: BinaryOp,
    left: &Value,
    right: &Value,
    depth: usize,
) {
    if depth != 0
        || !matches!(
            op,
            BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
        )
    {
        return;
    }
    with(|observer| {
        if observer.watching {
            observer.last = Some((
                address(expression),
                TestComparison {
                    span: expression.span,
                    whole: false,
                    left: operand(left),
                    right: operand(right),
                },
            ));
        }
    });
}

pub(super) fn end_condition(
    expression: &ResolvedExpr,
    value: bool,
    depth: usize,
) -> Option<Box<TestDecision>> {
    let ResolvedExprKind::If {
        condition,
        then_branch,
        else_branch,
    } = &expression.kind
    else {
        return None;
    };
    if depth != 0 {
        return None;
    }
    let branch = if value { then_branch } else { else_branch };
    with(|observer| {
        observer.watching = false;
        let decision = TestDecision {
            header: Span {
                end: then_branch.span.start,
                ..expression.span
            },
            value,
            comparison: observer.last.take().and_then(|(compared, comparison)| {
                let whole = deciding(condition, compared)?;
                Some(TestComparison {
                    whole,
                    ..comparison
                })
            }),
        };
        if observer.tails.contains(&address(expression)) {
            observer.decision = literal_result(branch).then(|| decision.clone());
        }
        Box::new(decision)
    })
}

/// The innermost `if` left by `return` is the deciding one.
pub(super) fn left_branch(decision: Option<Box<TestDecision>>, result: &Result<Value, Flow>) {
    let returning = matches!(
        result,
        Err(Flow::Lexical(
            super::lexical_control::ExitFlow::Return { .. }
        ))
    );
    if let (Some(decision), true) = (decision, returning) {
        with(|observer| {
            if !observer.returned {
                observer.returned = true;
                observer.decision = Some(*decision);
            }
        });
    }
}

/// `None` when `compared` is part of an argument instead of an operand of
/// `condition` under `!`, `&&` and `||`; otherwise whether it is all of it.
fn deciding(condition: &ResolvedExpr, compared: usize) -> Option<bool> {
    let mut pending = vec![(condition, true)];
    while let Some((expression, whole)) = pending.pop() {
        if address(expression) == compared {
            return Some(whole);
        }
        match &expression.kind {
            ResolvedExprKind::Unary {
                op: UnaryOp::Not,
                value,
            } => pending.push((value.as_ref(), whole)),
            ResolvedExprKind::Binary {
                op: BinaryOp::And | BinaryOp::Or,
                left,
                right,
                ..
            } => pending.extend([(left.as_ref(), false), (right.as_ref(), false)]),
            _ => {}
        }
    }
    None
}

fn literal_result(mut branch: &ResolvedExpr) -> bool {
    loop {
        match &branch.kind {
            ResolvedExprKind::Block { tail, .. } => branch = tail,
            ResolvedExprKind::LexicalExit {
                kind: LexicalExitKind::Return,
                value: Some(value),
                ..
            } => branch = value,
            ResolvedExprKind::Unary { value, .. } => branch = value,
            ResolvedExprKind::Int(_) => return true,
            _ => return false,
        }
    }
}

/// Text is what a failed test is about, so it is shown, escaped and bounded.
/// Other data keeps the rendering of contract arguments.
fn operand(value: &Value) -> String {
    let text = match value {
        Value::String(text) => Some(text.as_str()),
        _ => super::borrowed_text(value),
    };
    let Some(text) = text else {
        return value_text(value);
    };
    if text.len() <= MAX_STRING_BYTES {
        return format!("{text:?}");
    }
    let mut end = MAX_STRING_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{:?}... ({} bytes)", &text[..end], text.len())
}
