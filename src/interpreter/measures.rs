//! `decreases` measures of one watched evaluation.
//!
//! A measure is an ordinary hidden `let` to the evaluator. While a property
//! case runs, each value it gets is compared with the last one of the same
//! clause: that of the nearest enclosing call for a function, that of the
//! iteration before for a loop. Nothing is compared outside [`watch`].

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::{Flow, Value};
use crate::ast::{measure, Function, Program, Span, Statement, TypeDeclarationKind};
use crate::ast::{Expr, ExprKind};
use crate::hir::{function_value, ResolvedExprKind, ResolvedProgram, ResolvedStatement, ValueId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Repeats {
    Call,
    Loop,
}

/// A measure: the place of its expression and, in a program linked from
/// several files, whose places repeat, the binding that holds it.
type Site = (Option<ValueId>, (usize, usize));

/// The measures of a program.
pub(crate) type Sites = BTreeMap<Site, Repeats>;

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
    Measure(Site, i64),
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

/// Each function of `program` and each method of its classes.
fn declared(program: &Program) -> impl Iterator<Item = &Function> {
    let methods = program
        .types
        .iter()
        .flat_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        });
    program.functions.iter().chain(methods)
}

/// The places of the measures of one function and of its loops.
fn of_function(function: &Function) -> BTreeMap<(usize, usize), Repeats> {
    let mut places = BTreeMap::new();
    if let Some(measure) = measure::of(&function.body) {
        places.insert(place(measure.span), Repeats::Call);
    }
    function.body.visit_all_nodes(&mut |node: &Expr| {
        let ExprKind::Block { statements, .. } = &node.kind else {
            return;
        };
        for statement in statements {
            if let Statement::While { body, .. } = statement {
                if let Some(measure) = measure::of(body) {
                    places.insert(place(measure.span), Repeats::Loop);
                }
            }
        }
    });
    places
}

pub(crate) fn sites(program: &Program) -> Sites {
    declared(program)
        .flat_map(of_function)
        .map(|(place, repeats)| ((None, place), repeats))
        .collect()
}

/// The measures that the `sources` of a Project declare, in the program that
/// links them. A function is found by its identity, so a place is read only
/// within the function that was written there.
pub(crate) fn linked_sites(sources: &[Program], linked: &ResolvedProgram) -> Sites {
    let places: BTreeMap<&str, _> = sources
        .iter()
        .flat_map(declared)
        .map(|function| (function.stable_id.as_str(), of_function(function)))
        .filter(|(_, places)| !places.is_empty())
        .collect();
    let mut sites = Sites::new();
    let plain = linked
        .functions
        .iter()
        .map(|function| (&function.id, function));
    let instances = linked
        .function_instances
        .iter()
        .map(|instance| (&instance.template, &instance.function));
    for (id, function) in plain.chain(instances) {
        let Some(places) = places.get(id.as_str()) else {
            continue;
        };
        function_value::walk(function, |expression| {
            let ResolvedExprKind::Block { statements, .. } = &expression.kind else {
                return;
            };
            for statement in statements {
                if let ResolvedStatement::Let { binding, value, .. } = statement {
                    let place = place(value.span);
                    if let Some(&repeats) = places.get(&place) {
                        sites.insert((Some(binding.id.clone()), place), repeats);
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

/// Compare the value of the `let` of `binding`, whose initializer is at
/// `span`, when it is a measure.
pub(super) fn check(binding: &ValueId, span: Span, value: &Value) -> Result<(), Flow> {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        let Some(watch) = active.as_mut() else {
            return Ok(());
        };
        let written = (None, place(span));
        let key = if watch.sites.contains_key(&written) {
            written
        } else {
            (Some(binding.clone()), written.1)
        };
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
