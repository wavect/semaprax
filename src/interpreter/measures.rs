//! `decreases` measures of one watched evaluation.
//!
//! A measure is an ordinary hidden `let` to the evaluator. While a property
//! case runs, each value it gets is compared with the last one of the same
//! clause: that of the nearest enclosing call for a function, that of the
//! iteration before for a loop. Nothing is compared outside [`watch`].

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::{Flow, Value};
use crate::ast::{measure, Program, Span, Statement, TypeDeclarationKind};
use crate::ast::{Expr, ExprKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Repeats {
    Call,
    Loop,
}

/// The measures of a program by the place of their expression.
pub(crate) type Sites = BTreeMap<(usize, usize), Repeats>;

/// A measure that was not smaller than before, or was negative before.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct MeasureFailure {
    pub(crate) measure: Span,
    /// The call that repeated the function; `None` for a loop.
    pub(crate) call: Option<Span>,
    pub(crate) before: i64,
    pub(crate) after: i64,
}

enum Entry {
    Call(Span),
    Loop,
    Measure((usize, usize), i64),
}

struct Watch {
    sites: Sites,
    entries: Vec<Entry>,
    failure: Option<MeasureFailure>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

fn place(span: Span) -> (usize, usize) {
    (span.start, span.end)
}

pub(crate) fn sites(program: &Program) -> Sites {
    let mut sites = Sites::new();
    let methods = program
        .types
        .iter()
        .flat_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        });
    for function in program.functions.iter().chain(methods) {
        if let Some(measure) = measure::of(&function.body) {
            sites.insert(place(measure.span), Repeats::Call);
        }
        function.body.visit_all_nodes(&mut |node: &Expr| {
            let ExprKind::Block { statements, .. } = &node.kind else {
                return;
            };
            for statement in statements {
                if let Statement::While { body, .. } = statement {
                    if let Some(measure) = measure::of(body) {
                        sites.insert(place(measure.span), Repeats::Loop);
                    }
                }
            }
        });
    }
    sites
}

/// Run `run` on this thread and compare the measures at `sites`. The first
/// failure stops the evaluation.
pub(super) fn watch<T>(sites: &Sites, run: impl FnOnce() -> T) -> (T, Option<MeasureFailure>) {
    if sites.is_empty() {
        return (run(), None);
    }
    ACTIVE.with(|active| {
        *active.borrow_mut() = Some(Watch {
            sites: sites.clone(),
            entries: Vec::new(),
            failure: None,
        });
    });
    let value = run();
    let watch = ACTIVE.with(|active| active.borrow_mut().take());
    (value, watch.and_then(|watch| watch.failure))
}

pub(super) fn is_active() -> bool {
    ACTIVE.with(|active| active.borrow().is_some())
}

/// How many entries are live, for [`restore`].
pub(super) fn mark() -> usize {
    ACTIVE.with(|active| {
        let active = active.borrow();
        active.as_ref().map_or(0, |watch| watch.entries.len())
    })
}

/// Forget what a finished call or loop added.
pub(super) fn restore(mark: usize) {
    ACTIVE.with(|active| {
        if let Some(watch) = active.borrow_mut().as_mut() {
            watch.entries.truncate(mark);
        }
    });
}

fn enter(entry: Entry) -> usize {
    let mark = mark();
    ACTIVE.with(|active| {
        if let Some(watch) = active.borrow_mut().as_mut() {
            watch.entries.push(entry);
        }
    });
    mark
}

pub(super) fn enter_call(call: Span) -> usize {
    enter(Entry::Call(call))
}

pub(super) fn enter_loop() -> usize {
    enter(Entry::Loop)
}

/// Compare the value of the `let` initializer at `span` when it is a measure.
pub(super) fn check(span: Span, value: &Value) -> Result<(), Flow> {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let Some(watch) = active.as_mut() else {
            return Ok(());
        };
        let key = place(span);
        let (Some(repeats), Value::Int(after)) = (watch.sites.get(&key).copied(), value) else {
            return Ok(());
        };
        let before = watch
            .entries
            .iter_mut()
            .rev()
            .take_while(|entry| repeats == Repeats::Call || !matches!(entry, Entry::Loop))
            .find_map(|entry| match entry {
                Entry::Measure(found, value) if *found == key => Some(value),
                _ => None,
            });
        if let Some(value) = before {
            let before = *value;
            if before < 0 || *after >= before {
                let call = watch.entries.iter().rev().find_map(|entry| match entry {
                    Entry::Call(call) => Some(*call),
                    _ => None,
                });
                watch.failure = Some(MeasureFailure {
                    measure: span,
                    call: call.filter(|_| repeats == Repeats::Call),
                    before,
                    after: *after,
                });
                return Err(Flow::Guard("a `decreases` measure did not decrease"));
            }
            if repeats == Repeats::Loop {
                *value = *after;
                return Ok(());
            }
        }
        watch.entries.push(Entry::Measure(key, *after));
        Ok(())
    })
}
