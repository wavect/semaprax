//! The arithmetic of a function that cannot fail, whatever its input.
//!
//! An engine for WebAssembly keeps every overflow check, which costs more than the
//! operation it guards, where Clang removes most of them from native programs. Here a
//! number gets the interval of all values it can have: of literals, of what a remainder
//! leaves, of a loop counter between its start and its end, and of the results of those.
//! An operation whose result fits its type for all operands in their intervals needs no
//! check, and neither does a division by a positive number.
//!
//! The intervals do not depend on where in the function they are used. That of a
//! binding covers its first value and every value assigned to it. A counter is a binding
//! whose one assignment adds 1 right after `c < end` was true, as in the
//! `while c < end { let i = c; c = c + 1; … }` that a `for` loop becomes. So `c + 1` is
//! at most `end`, and `i` is below it.
use crate::ast::BinaryOp;
use crate::hir::{
    ExpressionId, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedStatement,
    ResolvedType, ValueId,
};
use std::collections::{HashMap, HashSet};

type Interval = (i128, i128);

/// Nested operands deeper than this count as any number of their type.
const MAX_DEPTH: usize = 48;

fn of_type(ty: &ResolvedType) -> Option<Interval> {
    match ty {
        ResolvedType::I64 => Some((i64::MIN.into(), i64::MAX.into())),
        ResolvedType::Usize => Some((0, u64::MAX.into())),
        _ => None,
    }
}

fn local(expression: &ResolvedExpr) -> Option<&ValueId> {
    match &expression.kind {
        ResolvedExprKind::Place(place) if place.projections.is_empty() => Some(&place.root),
        _ => None,
    }
}

struct Counter<'a> {
    counter: &'a ValueId,
    end: &'a ResolvedExpr,
    /// The addition `c + 1`.
    step: &'a ExpressionId,
    /// The bindings before it, which hold `c`.
    copies: Vec<&'a ValueId>,
}

/// The counter of a loop. Between the condition and the step only plain copies of
/// locals may be, so nothing changes it there.
fn counter<'a>(condition: &'a ResolvedExpr, body: &'a ResolvedExpr) -> Option<Counter<'a>> {
    let ResolvedExprKind::Binary {
        op: BinaryOp::Lt,
        left,
        right: end,
    } = &condition.kind
    else {
        return None;
    };
    let counter = local(left)?;
    of_type(&left.ty)?;
    let plain = local(end).is_some()
        || matches!(
            end.kind,
            ResolvedExprKind::Int(_) | ResolvedExprKind::Usize(_)
        );
    let ResolvedExprKind::Block { statements, .. } = &body.kind else {
        return None;
    };
    if !plain {
        return None;
    }
    let mut copies = Vec::new();
    for statement in statements {
        match statement {
            ResolvedStatement::Let { binding, value, .. } if binding.id != *counter => {
                if local(value)? == counter {
                    copies.push(&binding.id);
                }
            }
            ResolvedStatement::Assign {
                binding,
                field: None,
                value,
                ..
            } if binding.id == *counter => {
                let ResolvedExprKind::Binary {
                    op: BinaryOp::Add,
                    left,
                    right,
                } = &value.kind
                else {
                    return None;
                };
                let one = matches!(
                    right.kind,
                    ResolvedExprKind::Int(1) | ResolvedExprKind::Usize(1)
                );
                return (one && local(left) == Some(counter)).then_some(Counter {
                    counter,
                    end,
                    step: &value.id,
                    copies,
                });
            }
            _ => return None,
        }
    }
    None
}

#[derive(Default)]
struct Intervals<'a> {
    first: HashMap<&'a ValueId, &'a ResolvedExpr>,
    assigned: HashMap<&'a ValueId, Vec<&'a ResolvedExpr>>,
    /// Counter -> its end.
    ends: HashMap<&'a ValueId, &'a ResolvedExpr>,
    /// Copy of a counter below its end -> the counter.
    copies: HashMap<&'a ValueId, &'a ValueId>,
    known: HashMap<&'a ValueId, Interval>,
}

impl<'a> Intervals<'a> {
    fn of_binding(&mut self, id: &'a ValueId, ty: &ResolvedType, depth: usize) -> Option<Interval> {
        let any = of_type(ty)?;
        if let Some(known) = self.known.get(id) {
            return Some(*known);
        }
        // A parameter or a binding of a pattern has no first value here.
        let Some(first) = self.first.get(id).copied() else {
            return Some(any);
        };
        // While this one is not known, whatever depends on it may be any number.
        self.known.insert(id, any);
        let found = if let Some(counter) = self.copies.get(id).copied() {
            let below = self.of_binding(counter, ty, depth + 1)?;
            (below.0, (below.1 - 1).max(below.0))
        } else {
            let mut found = self.of(first, depth + 1)?;
            if let Some(end) = self.ends.get(id).copied() {
                found.1 = found.1.max(self.of(end, depth + 1)?.1);
            } else {
                for value in self.assigned.get(id).cloned().unwrap_or_default() {
                    let next = self.of(value, depth + 1)?;
                    found = (found.0.min(next.0), found.1.max(next.1));
                }
            }
            found
        };
        self.known.insert(id, found);
        Some(found)
    }

    /// Every value that `expression` can have, of type `i64` or `usize`.
    fn of(&mut self, expression: &'a ResolvedExpr, depth: usize) -> Option<Interval> {
        let any = of_type(&expression.ty)?;
        if depth > MAX_DEPTH {
            return Some(any);
        }
        Some(match &expression.kind {
            ResolvedExprKind::Int(value) => ((*value).into(), (*value).into()),
            ResolvedExprKind::Usize(value) => ((*value).into(), (*value).into()),
            ResolvedExprKind::Place(place) if place.projections.is_empty() => {
                self.of_binding(&place.root, &expression.ty, depth)?
            }
            ResolvedExprKind::Binary { op, left, right } => {
                // An operation that fails gives no value.
                match self.exact(*op, left, right, depth) {
                    Some((low, high)) if low <= any.1 && high >= any.0 => {
                        (low.max(any.0), high.min(any.1))
                    }
                    _ => any,
                }
            }
            _ => any,
        })
    }

    /// The interval of the result as if numbers had no bound, or `None` if the
    /// operation can fail otherwise or is not arithmetic.
    fn exact(
        &mut self,
        op: BinaryOp,
        left: &'a ResolvedExpr,
        right: &'a ResolvedExpr,
        depth: usize,
    ) -> Option<Interval> {
        if !matches!(
            op,
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
        ) {
            return None;
        }
        let a = self.of(left, depth + 1)?;
        let b = self.of(right, depth + 1)?;
        Some(match op {
            BinaryOp::Add => (a.0 + b.0, a.1 + b.1),
            BinaryOp::Sub => (a.0 - b.1, a.1 - b.0),
            BinaryOp::Mul => {
                let ends = [(a.0, b.0), (a.0, b.1), (a.1, b.0), (a.1, b.1)]
                    .map(|(x, y)| x.saturating_mul(y));
                (*ends.iter().min()?, *ends.iter().max()?)
            }
            _ if b.0 <= 0 => return None,
            BinaryOp::Div => (
                if a.0 < 0 { a.0 / b.0 } else { a.0 / b.1 },
                if a.1 < 0 { a.1 / b.1 } else { a.1 / b.0 },
            ),
            _ => (a.0.min(0).max(1 - b.1), a.1.max(0).min(b.1 - 1)),
        })
    }
}

/// The operations on `i64` and `usize` in the body of `function` that cannot fail.
pub(super) fn cannot_fail(function: &ResolvedFunction) -> HashSet<ExpressionId> {
    let mut intervals = Intervals::default();
    let mut operations = Vec::new();
    let mut counters = Vec::new();
    crate::hir::function_value::walk(function, |expression| match &expression.kind {
        ResolvedExprKind::Binary { op, left, right } => {
            operations.push((expression, *op, &**left, &**right));
        }
        ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } => {
            for statement in statements {
                match statement {
                    ResolvedStatement::Let { binding, value, .. } => {
                        intervals.first.insert(&binding.id, value);
                    }
                    ResolvedStatement::Assign { binding, value, .. } => {
                        intervals
                            .assigned
                            .entry(&binding.id)
                            .or_default()
                            .push(value);
                    }
                    ResolvedStatement::While {
                        condition, body, ..
                    }
                    | ResolvedStatement::LexicalWhile {
                        condition, body, ..
                    } => counters.extend(counter(condition, body)),
                    _ => {}
                }
            }
        }
        _ => {}
    });
    let mut found = HashSet::new();
    for counter in counters {
        // The step never fails, even if the loop is not the only one to change `c`.
        found.insert(counter.step.clone());
        let alone = intervals
            .assigned
            .get(counter.counter)
            .is_some_and(|values| values.len() == 1);
        if !alone || !intervals.first.contains_key(counter.counter) {
            continue;
        }
        intervals.ends.insert(counter.counter, counter.end);
        for copy in counter.copies {
            if !intervals.assigned.contains_key(copy) {
                intervals.copies.insert(copy, counter.counter);
            }
        }
    }
    for (expression, op, left, right) in operations {
        let Some(any) = of_type(&expression.ty) else {
            continue;
        };
        if intervals
            .exact(op, left, right, 0)
            .is_some_and(|(low, high)| any.0 <= low && high <= any.1)
        {
            found.insert(expression.id.clone());
        }
    }
    found
}

/// The opcode of an operation that needs no check.
pub(super) fn opcode(op: BinaryOp, ty: &ResolvedType) -> Option<u8> {
    let signed = match ty {
        ResolvedType::I64 => true,
        ResolvedType::Usize => false,
        _ => return None,
    };
    Some(match op {
        BinaryOp::Add => 0x7c,
        BinaryOp::Sub => 0x7d,
        BinaryOp::Mul => 0x7e,
        BinaryOp::Div if signed => 0x7f,
        BinaryOp::Div => 0x80,
        BinaryOp::Rem if signed => 0x81,
        BinaryOp::Rem => 0x82,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// How many operations of `main` need no check, and how many keep theirs.
    fn count(body: &str) -> (usize, usize) {
        let source = format!(
            "module test.ranges;\n@id(\"app.main\") fn main() -> i64 {{ let mut t = 0; let mut c = 0; let end = 9; {body} t }}\n"
        );
        let program = crate::parse(&source, Path::new("ranges.spx")).unwrap();
        let program = crate::hir::resolve(&program).unwrap();
        let function = &program.functions[0];
        let found = cannot_fail(function);
        let mut all = 0;
        crate::hir::function_value::walk(function, |expression| {
            if let ResolvedExprKind::Binary { op, .. } = &expression.kind {
                all += usize::from(opcode(*op, &expression.ty).is_some());
            }
        });
        (found.len(), all - found.len())
    }

    #[test]
    fn a_step_right_after_the_comparison_needs_no_check() {
        for body in [
            "for i in 0..9 { t = i; }",
            "for i in 0..end { t = i; }",
            "for i in 0usize..9usize { t = 1; }",
            "while c < end { c = c + 1; t = c; }",
            "while c < end { let i = c; c = c + 1; t = i; }",
        ] {
            assert_eq!(count(body), (1, 0), "{body}");
        }
        for body in [
            "while c <= end { c = c + 1; t = c; }",
            "while c < end { t = c; c = c + 1; }",
            "while t < end { c = c + 1; t = c; }",
            "while c != end { c = c + 1; t = c; }",
            "while end < 10 && c < end { c = c + 1; t = c; }",
        ] {
            assert_eq!(count(body), (0, 1), "{body}");
        }
        // Another assignment may give the counter any value, not the step itself.
        assert_eq!(
            count("while c < end { c = c + 1; t = c * 2; c = t; }"),
            (1, 1)
        );
    }

    #[test]
    fn only_a_result_that_always_fits_needs_no_check() {
        // The step, `i * i`, `… + i` and `i - 9`.
        assert_eq!(
            count("for i in 0..12000 { t = i * i + i; c = i - 9; }"),
            (4, 0)
        );
        // `(t + 7) * 5` of a remainder, and the remainder itself.
        assert_eq!(count("while end > c { t = (t + 7) * 5 % 1009; }"), (3, 0));
        // A sum has no bound, a product of two of these neither.
        assert_eq!(count("for i in 0..9 { t = t + i; }"), (1, 1));
        assert_eq!(count("for i in 0..3000000000 { t = i * i * 3; }"), (2, 1));
        // A divisor that may be 0 or -1.
        assert_eq!(count("for i in 0..9 { t = 7 / i; }"), (1, 1));
        assert_eq!(count("for i in 0..9 { t = 7 % (i + 1); }"), (3, 0));
        assert_eq!(count("t = c / -1;"), (0, 1));
    }
}
