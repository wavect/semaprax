//! For which values of one place a condition can hold.
//!
//! The answer is a pair: the condition holds for no value outside `may`, and
//! for every value inside `must`. A part that this module cannot read has
//! every value in `may` and none in `must`, so it never leads to a finding.
use super::vacuous::{always, number};
use semaprax::ast::{BinaryOp as B, UnaryOp};
use semaprax::hir::{Place, ResolvedExpr, ResolvedExprKind as E, ResolvedType};

/// Sorted ranges, both ends included, with a gap between any two.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Set(Vec<(i128, i128)>);

impl Set {
    pub(super) fn empty() -> Self {
        Self(Vec::new())
    }

    pub(super) fn point(value: i128) -> Self {
        Self(vec![(value, value)])
    }

    /// Every value of a scalar type without NaN.
    pub(super) fn of(ty: &ResolvedType) -> Option<Self> {
        let (low, high) = match ty {
            ResolvedType::I64 => (i64::MIN.into(), i64::MAX.into()),
            ResolvedType::I32 => (i32::MIN.into(), i32::MAX.into()),
            ResolvedType::U8 => (0, u8::MAX.into()),
            ResolvedType::Usize => (0, u64::MAX.into()),
            // Includes the surrogates, which no `char` has.
            ResolvedType::Char => (0, 0x10_FFFF),
            ResolvedType::Bool => (0, 1),
            _ => return None,
        };
        Some(Self(vec![(low, high)]))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn union(&self, other: &Self) -> Self {
        let mut ranges = [self.0.as_slice(), other.0.as_slice()].concat();
        ranges.sort_unstable();
        let mut joined: Vec<(i128, i128)> = Vec::with_capacity(ranges.len());
        for (low, high) in ranges {
            match joined.last_mut() {
                Some(last) if low <= last.1 + 1 => last.1 = last.1.max(high),
                _ => joined.push((low, high)),
            }
        }
        Self(joined)
    }

    pub(super) fn intersect(&self, other: &Self) -> Self {
        let mut ranges = Vec::new();
        let (mut left, mut right) = (self.0.iter().peekable(), other.0.iter().peekable());
        while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
            let (low, high) = (a.0.max(b.0), a.1.min(b.1));
            if low <= high {
                ranges.push((low, high));
            }
            if a.1 < b.1 {
                left.next();
            } else {
                right.next();
            }
        }
        Self(ranges)
    }

    fn without(&self, other: &Self) -> Self {
        let mut ranges = Vec::new();
        for &(start, high) in &self.0 {
            let mut low = start;
            for &(from, to) in &other.0 {
                if to < low || from > high {
                    continue;
                }
                if low < from {
                    ranges.push((low, from - 1));
                }
                low = to + 1;
            }
            if low <= high {
                ranges.push((low, high));
            }
        }
        Self(ranges)
    }

    pub(super) fn within(&self, other: &Self) -> bool {
        self.without(other).is_empty()
    }
}

pub(super) struct Region {
    pub(super) may: Set,
    pub(super) must: Set,
}

/// The values of `place`, out of `all`, for which `condition` holds.
pub(super) fn region(condition: &ResolvedExpr, place: &Place, all: &Set) -> Region {
    if !plain(condition) {
        return Region {
            may: all.clone(),
            must: Set::empty(),
        };
    }
    let exact = |set: Set| Region {
        may: set.clone(),
        must: set,
    };
    match &condition.kind {
        E::Bool(true) => exact(all.clone()),
        E::Bool(false) => exact(Set::empty()),
        E::Place(read) if read == place => exact(Set::point(1).intersect(all)),
        E::Unary {
            op: UnaryOp::Not,
            value,
        } => {
            let inner = region(value, place, all);
            Region {
                may: all.without(&inner.must),
                must: all.without(&inner.may),
            }
        }
        E::Binary { op, left, right } if matches!(op, B::And | B::Or) => {
            let (left, right) = (region(left, place, all), region(right, place, all));
            if *op == B::And {
                Region {
                    may: left.may.intersect(&right.may),
                    must: left.must.intersect(&right.must),
                }
            } else {
                Region {
                    may: left.may.union(&right.may),
                    must: left.must.union(&right.must),
                }
            }
        }
        E::Binary { op, left, right } => {
            let reads = |side: &ResolvedExpr| matches!(&side.kind, E::Place(read) if read == place);
            let (op, limit) = match (number(left), number(right)) {
                (None, Some(limit)) if reads(left) => (*op, limit),
                (Some(limit), None) if reads(right) => (mirrored(*op), limit),
                _ => {
                    return match always(condition) {
                        Some(true) => exact(all.clone()),
                        Some(false) => exact(Set::empty()),
                        None => Region {
                            may: all.clone(),
                            must: Set::empty(),
                        },
                    }
                }
            };
            let below = Set(vec![(i128::MIN / 2, limit - 1)]);
            let point = Set::point(limit);
            match op {
                B::Eq => exact(all.intersect(&point)),
                B::Ne => exact(all.without(&point)),
                B::Lt => exact(all.intersect(&below)),
                B::Le => exact(all.intersect(&below.union(&point))),
                B::Gt => exact(all.without(&below.union(&point))),
                B::Ge => exact(all.without(&below)),
                _ => Region {
                    may: all.clone(),
                    must: Set::empty(),
                },
            }
        }
        _ => Region {
            may: all.clone(),
            must: Set::empty(),
        },
    }
}

fn mirrored(op: B) -> B {
    match op {
        B::Lt => B::Gt,
        B::Le => B::Ge,
        B::Gt => B::Lt,
        B::Ge => B::Le,
        other => other,
    }
}

/// The value that a condition has whenever its evaluation ends.
pub(super) fn decided(condition: &ResolvedExpr) -> Option<bool> {
    if !plain(condition) {
        return None;
    }
    if let Some(value) = always(condition) {
        return Some(value);
    }
    let mut reads = Vec::new();
    places(condition, &mut reads);
    reads.into_iter().find_map(|(place, ty)| {
        let all = Set::of(ty)?;
        let region = region(condition, place, &all);
        if region.may.is_empty() {
            Some(false)
        } else {
            (region.must == all).then_some(true)
        }
    })
}

/// Every place that a plain condition reads by itself, with its type.
pub(super) fn places<'a>(expr: &'a ResolvedExpr, found: &mut Vec<(&'a Place, &'a ResolvedType)>) {
    match &expr.kind {
        E::Place(place) if !found.iter().any(|(known, _)| *known == place) => {
            found.push((place, &expr.ty));
        }
        E::Unary { value, .. } => places(value, found),
        E::Binary { left, right, .. } => {
            places(left, found);
            places(right, found);
        }
        _ => {}
    }
}

/// Nothing inside changes a local, so each place has one value throughout.
fn plain(expr: &ResolvedExpr) -> bool {
    match &expr.kind {
        E::Place(_) | E::BorrowPlace { .. } | E::Bool(_) => true,
        E::Float32(_) | E::Float64(_) | E::String(_) | E::BorrowedUtf8Literal(_) => true,
        E::Unary { value, .. } => plain(value),
        E::Binary { left, right, .. } => plain(left) && plain(right),
        E::Call { args, .. } => args.iter().all(plain),
        _ => number(expr).is_some(),
    }
}
