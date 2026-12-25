//! `while`, which a range `for` is too: what holds at the head of every iteration, found without any
//! written invariant.
//!
//! The head is described for each value of the assigned bools by upper bounds
//! on differences: between an assigned number, or the length of an assigned
//! vector, and zero, an unchanged value or another assigned one. The bounds
//! start as the entry path has them. The body runs from the head; what its ends
//! do not keep is weakened, at most `WIDENINGS` times, then dropped, until
//! nothing changes. `continue` returns to the head as the end of the body does.
//! What remains holds on entry and at every return to the head, so it holds
//! wherever the condition turns false, and `break` leaves from a state that the
//! body reached from it. The `return`s are those of the last, stable round.
use super::{constant, eval, fact, within, Path, Range, Term, Value, Walk, PATHS};
use semaprax::ast::LexicalExitKind;
use semaprax::hir::{ResolvedExpr, ResolvedType, ValueId};
use std::collections::{BTreeMap, BTreeSet};

const WIDENINGS: u8 = 3;
const ROUNDS: usize = 32;
/// Values of the assigned bools that are told apart.
const HEADS: usize = 16;

/// `item - reference <= most`, or `reference - item <= most` when `below`.
type Pair = (usize, usize, bool);
type Bounds = BTreeMap<Pair, (i128, u8)>;
type Head = BTreeMap<Vec<i128>, Bounds>;

/// What the loop assigns, and the unchanged values it is compared with.
struct Shape {
    /// The number of this run.
    site: usize,
    flags: Vec<ValueId>,
    /// An assigned number, or a vector whose length is bounded.
    items: Vec<(ValueId, bool)>,
    fixed: Vec<Value>,
}

impl Shape {
    fn new(
        walk: &mut Walk,
        site: usize,
        entry: &mut Path,
        changed: &BTreeSet<ValueId>,
    ) -> Option<Self> {
        let mut shape = Self {
            site,
            flags: Vec::new(),
            items: Vec::new(),
            fixed: vec![constant(0)],
        };
        for id in changed {
            match walk.types.get(id)? {
                ResolvedType::Bool => shape.flags.push(id.clone()),
                ty => shape.items.push((id.clone(), Range::of(ty).is_none())),
            }
        }
        let unchanged: Vec<Value> = entry
            .env
            .iter()
            .filter(|(id, _)| !changed.contains(*id))
            .map(|(_, value)| *value)
            .collect();
        for value in unchanged {
            let length = walk.length(value);
            within(entry, length, Range::of(&ResolvedType::Usize)?);
            for value in [value, length] {
                if !shape.fixed.contains(&value) {
                    shape.fixed.push(value);
                }
            }
        }
        Some(shape)
    }

    fn key(&self, path: &Path) -> Option<Vec<i128>> {
        self.flags
            .iter()
            .map(|id| {
                let value = path.env.get(id)?;
                (value.name == 0).then_some(value.offset)
            })
            .collect()
    }

    fn items(&self, walk: &mut Walk, path: &Path) -> Option<Vec<Value>> {
        self.items
            .iter()
            .map(|(id, vector)| {
                let value = *path.env.get(id)?;
                Some(if *vector { walk.length(value) } else { value })
            })
            .collect()
    }

    /// Every bound that `path` gives.
    fn observe(&self, walk: &mut Walk, path: &Path) -> Option<BTreeMap<Pair, i128>> {
        let items = self.items(walk, path)?;
        let references: Vec<Value> = self.fixed.iter().chain(&items).copied().collect();
        let mut found = BTreeMap::new();
        for (at, &item) in items.iter().enumerate() {
            let from_item = walk.distances(path, Some(item.name))?;
            for (to, &reference) in references.iter().enumerate() {
                if to == self.fixed.len() + at {
                    continue;
                }
                let from_reference = walk.distances(path, Some(reference.name))?;
                let most = |left: Value, right: Value, distance: Option<i128>| {
                    Some(
                        distance?
                            .saturating_add(left.offset)
                            .saturating_sub(right.offset),
                    )
                };
                if let Some(above) = most(item, reference, from_reference[item.name]) {
                    found.insert((at, to, false), above);
                }
                if let Some(below) = most(reference, item, from_item[reference.name]) {
                    found.insert((at, to, true), below);
                }
            }
        }
        Some(found)
    }

    /// Any state at the head with these flags and bounds.
    fn path(&self, walk: &mut Walk, entry: &Path, key: &[i128], bounds: &Bounds) -> Option<Path> {
        let mut path = entry.clone();
        for (id, &flag) in self.flags.iter().zip(key) {
            path.env.insert(id.clone(), constant(flag));
        }
        for (id, vector) in &self.items {
            let value = walk.name(Term::Head(self.site, id.clone()));
            if *vector {
                let length = walk.length(value);
                within(&mut path, length, Range::of(&ResolvedType::Usize)?);
            } else {
                within(&mut path, value, Range::of(walk.types.get(id)?)?);
            }
            path.env.insert(id.clone(), value);
        }
        let items = self.items(walk, &path)?;
        let references: Vec<Value> = self.fixed.iter().chain(&items).copied().collect();
        for (&(item, reference, below), &(most, _)) in bounds {
            let (item, reference) = (items[item], references[reference]);
            if below {
                fact(&mut path, reference, item, most);
            } else {
                fact(&mut path, item, reference, most);
            }
        }
        Some(path)
    }
}

/// Weaken `head` so that it covers `path`; `true` when it changed.
fn cover(shape: &Shape, walk: &mut Walk, head: &mut Head, path: &Path) -> Option<bool> {
    let key = shape.key(path)?;
    let seen = shape.observe(walk, path)?;
    let Some(bounds) = head.get_mut(&key) else {
        let bounds = seen.into_iter().map(|(pair, most)| (pair, (most, 0)));
        head.insert(key, bounds.collect());
        return Some(true);
    };
    let mut changed = false;
    bounds.retain(|pair, (most, widened)| match seen.get(pair) {
        Some(&now) if now <= *most => true,
        Some(&now) if *widened < WIDENINGS => {
            (*most, *widened, changed) = (now, *widened + 1, true);
            true
        }
        _ => {
            changed = true;
            false
        }
    });
    Some(changed)
}

/// Names that `path` holds with another value than `entry`, not yet `known`.
fn assigned(entry: &Path, path: &Path, known: &mut BTreeSet<ValueId>) -> bool {
    let mut more = false;
    for (id, value) in &entry.env {
        if path.env.get(id) != Some(value) {
            more |= known.insert(id.clone());
        }
    }
    more
}

/// The paths on which the loop ends.
pub(super) fn run(
    walk: &mut Walk,
    condition: &ResolvedExpr,
    body: &ResolvedExpr,
    entry: Path,
) -> Option<Vec<Path>> {
    walk.loops += 1;
    let site = walk.loops;
    let mut changed = BTreeSet::new();
    let before = walk.returns.len();
    'assigned: loop {
        let mut entry = entry.clone();
        let shape = Shape::new(walk, site, &mut entry, &changed)?;
        let mut head = Head::new();
        cover(&shape, walk, &mut head, &entry)?;
        for _ in 0..ROUNDS {
            walk.returns.truncate(before);
            let mut stable = true;
            let mut ends = Vec::new();
            for (key, bounds) in head.clone() {
                let path = shape.path(walk, &entry, &key, &bounds)?;
                if !walk.feasible(&path) {
                    continue;
                }
                for (path, truth) in eval(walk, condition, path, false)? {
                    if truth.offset == 0 {
                        if assigned(&entry, &path, &mut changed) {
                            continue 'assigned;
                        }
                        ends.push(path);
                        continue;
                    }
                    let mark = walk.exits.len();
                    let mut back: Vec<Path> = eval(walk, body, path, false)?
                        .into_iter()
                        .map(|(path, _)| path)
                        .collect();
                    for (target, kind, path) in walk.exits.split_off(mark) {
                        if target != condition.id {
                            walk.exits.push((target, kind, path));
                        } else if kind == LexicalExitKind::Continue {
                            back.push(path);
                        } else {
                            if assigned(&entry, &path, &mut changed) {
                                continue 'assigned;
                            }
                            ends.push(path);
                        }
                    }
                    for path in back {
                        if assigned(&entry, &path, &mut changed) {
                            continue 'assigned;
                        }
                        stable &= !cover(&shape, walk, &mut head, &path)?;
                    }
                }
                if ends.len() > PATHS || head.len() > HEADS {
                    return None;
                }
            }
            if stable {
                return Some(ends);
            }
        }
        return None;
    }
}
