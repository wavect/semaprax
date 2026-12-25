//! The vector and byte operations a path may pass through. Each gives a value
//! that depends only on its arguments, so it has one name per argument list;
//! lengths are numbers of those names. An operation that returns has succeeded,
//! so a clause may hold only the length reads, which cannot fail.
use super::{constant, eval, within, Path, Paths, Range, Term, Value, Walk, PATHS};
use semaprax::hir::ResolvedExpr;

const BYTES_LEN: &str = "core.bytes.len";
const VEC_LEN: &str = "core.vec.len";
const ZEROED: &str = "core.bytes.zeroed";
const COPY: &str = "core.bytes.copy";
const WITH_CAPACITY: &str = "core.vec.with-capacity";
const PUSH: &str = "core.vec.push";

pub(super) fn known(callee: &str) -> bool {
    matches!(
        callee,
        BYTES_LEN
            | VEC_LEN
            | ZEROED
            | COPY
            | WITH_CAPACITY
            | PUSH
            | "core.bytes.get"
            | "core.vec.get"
            | "core.str.len_bytes"
            | "core.string.len"
            | "core.string.byte_at"
    )
}

pub(super) fn call(
    walk: &mut Walk,
    callee: &str,
    args: &[ResolvedExpr],
    every: Option<Range>,
    path: Path,
    clause: bool,
) -> Option<Paths> {
    let length = matches!(callee, BYTES_LEN | VEC_LEN);
    if clause && !length {
        return None;
    }
    let mut open: Vec<(Path, Vec<Value>)> = vec![(path, Vec::new())];
    for arg in args {
        let mut next = Vec::new();
        for (path, values) in open {
            for (path, value) in eval(walk, arg, path, clause)? {
                let mut values = values.clone();
                values.push(value);
                next.push((path, values));
            }
            if next.len() > PATHS {
                return None;
            }
        }
        open = next;
    }
    let mut found = Vec::new();
    for (mut path, values) in open {
        let value = match values[..] {
            [of] if length => walk.length(of),
            _ => walk.name(Term::Made(callee.to_owned(), values)),
        };
        if let Some(every) = every {
            within(&mut path, value, every);
        }
        if walk.feasible(&path) {
            found.push((path, value));
        }
    }
    Some(found)
}

impl Walk<'_, '_> {
    /// The number of elements of a vector or byte value.
    pub(super) fn length(&mut self, of: Value) -> Value {
        let made = match of.name.checked_sub(1).map(|at| &self.terms[at]) {
            Some(Term::Made(callee, args)) => Some((callee.clone(), args.clone())),
            _ => None,
        };
        if let Some((callee, args)) = made {
            match (callee.as_str(), &args[..]) {
                (ZEROED, &[length]) => return length,
                (WITH_CAPACITY, _) => return constant(0),
                (COPY, &[source]) => return self.length(source),
                (PUSH, &[vector, _]) => {
                    let mut length = self.length(vector);
                    length.offset = length.offset.saturating_add(1);
                    return length;
                }
                _ => {}
            }
        }
        self.name(Term::Length(of))
    }
}
