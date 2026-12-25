//! Loop heads. A certificate lists, for a loop, the variables one pass may
//! change and linear facts about the head. Nothing is inferred here: each fact
//! is shown where the loop is entered and again after one pass from any state
//! that meets all of them, and every variable that is not listed must come out
//! of the pass with the value it went in with.
//!
//! Every time a loop is walked, the listed variables get new variables of
//! their own. So two walks of one loop never share a value, whatever leads to
//! them. A call is read by its callee's contract, so a callee's loop is never
//! walked from here.

use std::collections::{BTreeMap, BTreeSet};

use super::{Linear, Obligation, Path, Value, Walk, PATHS, T};
use crate::hir::{ResolvedExpr, ResolvedExprKind as E, ValueId};

/// `constant + sum of coefficient * variable <= 0`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in super::super) struct Fact {
    pub(in super::super) terms: Vec<(String, i64)>,
    pub(in super::super) constant: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in super::super) struct Head {
    pub(in super::super) changed: BTreeSet<String>,
    pub(in super::super) facts: Vec<Fact>,
}

/// By the identity of the loop's condition.
pub(in super::super) type Heads = BTreeMap<String, Head>;

/// What a search for loop heads may start from: the integer variables where the
/// loop is entered, each with its value if that is one constant on every way
/// in, and the constants in the condition.
#[derive(Clone, Debug, Default)]
pub(in super::super) struct Seen {
    pub(in super::super) variables: BTreeMap<String, Option<i128>>,
    pub(in super::super) literals: BTreeSet<i128>,
}

/// One fact of one head that has to be shown.
pub(in super::super) struct Kept {
    pub(in super::super) site: String,
    pub(in super::super) fact: usize,
    pub(in super::super) obligation: Obligation,
}

fn literals(expr: &ResolvedExpr, found: &mut BTreeSet<i128>) {
    match &expr.kind {
        E::Int(value) => {
            found.insert((*value).into());
        }
        E::Int32(value) => {
            found.insert((*value).into());
        }
        E::Uint8(value) => {
            found.insert((*value).into());
        }
        E::Usize(value) => {
            found.insert((*value).into());
        }
        E::Char(value) => {
            found.insert((*value).into());
        }
        E::Binary { left, right, .. } => {
            literals(left, found);
            literals(right, found);
        }
        _ => {}
    }
}

impl Walk<'_> {
    /// The paths on which the loop ends, for each way in.
    pub(super) fn turn(
        &mut self,
        open: Vec<Path>,
        condition: &ResolvedExpr,
        body: &ResolvedExpr,
    ) -> Option<Vec<Path>> {
        if self.premise || self.checking {
            return self.unread("a loop in a clause");
        }
        let site = condition.id.as_str().to_owned();
        let head = self.heads.get(&site).cloned().unwrap_or_default();
        self.note(&site, condition, &open);
        let mut out = Vec::new();
        for path in open {
            self.keeps(&site, &head, &path)?;
            for top in self.any_head(&head, path)? {
                for (path, truth) in self.eval(top.clone(), condition)? {
                    self.unchanged(&site, &head, &top, &path);
                    match truth {
                        Value::Bool(false) => out.push(path),
                        Value::Bool(true) => {
                            for (path, _) in self.eval(path, body)? {
                                self.unchanged(&site, &head, &top, &path);
                                self.keeps(&site, &head, &path)?;
                            }
                        }
                        Value::Int(_) => return None,
                    }
                }
                if out.len() > PATHS || self.kept.len() > PATHS * PATHS {
                    return self.unread("more than 256 paths");
                }
            }
        }
        Some(out)
    }

    fn note(&mut self, site: &str, condition: &ResolvedExpr, open: &[Path]) {
        let mut seen = Seen::default();
        literals(condition, &mut seen.literals);
        if let Some(first) = open.first() {
            for (id, value) in &first.env {
                if !matches!(value, Value::Int(_)) {
                    continue;
                }
                let constant = |path: &Path| match path.env.get(id) {
                    Some(Value::Int(value)) if value.terms.is_empty() => Some(value.constant),
                    _ => None,
                };
                let shared = constant(first)
                    .filter(|value| open.iter().all(|path| constant(path) == Some(*value)));
                seen.variables.insert(id.as_str().to_owned(), shared);
            }
        }
        self.seen.entry(site.to_owned()).or_insert(seen);
    }

    /// Show every fact of `head` on `path`.
    fn keeps(&mut self, site: &str, head: &Head, path: &Path) -> Option<()> {
        for (index, fact) in head.facts.iter().enumerate() {
            let goal = self.stated(fact, path)?;
            let facts = path.facts.clone();
            self.kept.push(Kept {
                site: site.to_owned(),
                fact: index,
                obligation: Obligation { facts, goal },
            });
        }
        Some(())
    }

    fn stated(&mut self, fact: &Fact, path: &Path) -> Option<Linear> {
        let mut sum = Linear::constant(fact.constant.into());
        for (name, coefficient) in &fact.terms {
            let found = path.env.iter().find(|(id, _)| id.as_str() == name);
            let Some((_, Value::Int(value))) = found else {
                return self.unread("a loop head naming no integer variable");
            };
            sum = sum.add(value, (*coefficient).into())?;
        }
        Some(sum)
    }

    /// Any state at the head that keeps the unlisted variables of `path` and
    /// meets the facts.
    fn any_head(&mut self, head: &Head, path: Path) -> Option<Vec<Path>> {
        let changed: Vec<ValueId> = path
            .env
            .keys()
            .filter(|id| head.changed.contains(id.as_str()))
            .cloned()
            .collect();
        if changed.len() != head.changed.len() {
            return self.unread("a loop head naming no variable");
        }
        let mut open = vec![path];
        for id in changed {
            let Some(ty) = self.types.get(&id).cloned() else {
                return self.unread("a loop head changing a value that is never assigned");
            };
            let mut next = Vec::new();
            for mut path in open {
                if matches!(ty, T::Bool) {
                    for truth in [true, false] {
                        let mut path = path.clone();
                        path.env.insert(id.clone(), Value::Bool(truth));
                        next.push(path);
                    }
                } else {
                    let value = self.opaque(&mut path, &ty)?;
                    path.env.insert(id.clone(), value);
                    next.push(path);
                }
            }
            if next.len() > PATHS {
                return self.unread("more than 256 paths");
            }
            open = next;
        }
        for path in &mut open {
            for fact in &head.facts {
                let fact = self.stated(fact, path)?;
                path.facts.push(fact);
            }
        }
        Some(open)
    }

    /// Note every variable that `path` holds with another value than `top`
    /// although `head` does not list it.
    fn unchanged(&mut self, site: &str, head: &Head, top: &Path, path: &Path) {
        for (id, value) in &top.env {
            if !head.changed.contains(id.as_str()) && path.env.get(id) != Some(value) {
                self.unstable
                    .insert((site.to_owned(), id.as_str().to_owned()));
            }
        }
    }
}
