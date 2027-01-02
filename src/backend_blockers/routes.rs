//! The call paths to blocked declarations, and the calls that carry them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{json, Value};

use crate::call_index::PersistentCallIndex;
use crate::hir::DeclarationId;

/// Functions on all paths, where paths with the same beginning share it. Also
/// bounds the search, since a program can have exponentially many paths.
pub(super) const MAX_SEGMENTS: usize = 4096;
/// The most calls that [`detach`] looks for.
const MAX_DETACHED: usize = 64;

/// The persistent call graph, with the closures that [`Self::add`] brings in.
pub(super) struct Calls {
    by_owner: BTreeMap<DeclarationId, BTreeSet<DeclarationId>>,
    by_callee: BTreeMap<DeclarationId, BTreeSet<DeclarationId>>,
}

impl Calls {
    pub(super) fn new(index: &PersistentCallIndex) -> Self {
        Self {
            by_owner: index.calls_by_owner().clone(),
            by_callee: index.callers_by_callee().clone(),
        }
    }

    pub(super) fn add(&mut self, caller: &DeclarationId, callee: &DeclarationId) {
        let calls = self.by_owner.entry(caller.clone()).or_default();
        calls.insert(callee.clone());
        let callers = self.by_callee.entry(callee.clone()).or_default();
        callers.insert(caller.clone());
    }

    pub(super) fn calls_by_owner(&self) -> &BTreeMap<DeclarationId, BTreeSet<DeclarationId>> {
        &self.by_owner
    }

    fn callers_by_callee(&self) -> &BTreeMap<DeclarationId, BTreeSet<DeclarationId>> {
        &self.by_callee
    }
}

/// A tree of every path from the entry to a blocked declaration that repeats no
/// function. Shorter paths come first, equal lengths in the order of the IDs.
#[derive(Default)]
pub(super) struct Routes {
    /// The caller's position, which is smaller than the own one, and the ID.
    tree: Vec<(Option<usize>, DeclarationId)>,
    wanted: BTreeSet<DeclarationId>,
    /// Whether no path is missing.
    pub(super) complete: bool,
}

impl Routes {
    pub(super) fn trace(
        index: &Calls,
        root: &DeclarationId,
        wanted: &BTreeSet<DeclarationId>,
        limit: usize,
    ) -> Self {
        // Only a function that leads to a blocked one is followed.
        let mut leads = wanted.clone();
        let mut pending = wanted.iter().collect::<Vec<_>>();
        while let Some(id) = pending.pop() {
            for caller in index.callers_by_callee().get(id).into_iter().flatten() {
                if leads.insert(caller.clone()) {
                    pending.push(caller);
                }
            }
        }
        let mut tree = Vec::new();
        let mut complete = wanted.is_empty() || limit > 0;
        if complete && !wanted.is_empty() {
            tree.push((None, root.clone()));
        }
        let mut at = 0;
        'search: while at < tree.len() {
            let calls = index.calls_by_owner().get(&tree[at].1);
            for callee in calls.into_iter().flatten() {
                if !leads.contains(callee) || on_path(&tree, at, callee) {
                    continue;
                }
                if tree.len() == limit {
                    complete = false;
                    break 'search;
                }
                tree.push((Some(at), callee.clone()));
            }
            at += 1;
        }
        Self {
            tree: pruned(tree, wanted),
            wanted: wanted.clone(),
            complete,
        }
    }

    /// `[caller position or null, ID]` for each function.
    pub(super) fn segments(&self) -> Value {
        self.tree
            .iter()
            .map(|(caller, id)| json!([caller, id.as_str()]))
            .collect()
    }

    /// The positions where a path to the blocked `id` ends.
    pub(super) fn ends(&self, id: Option<&str>) -> Vec<usize> {
        let positions = self.tree.iter().enumerate();
        positions
            .filter(|(_, (_, at))| Some(at.as_str()) == id && self.wanted.contains(at))
            .map(|(position, _)| position)
            .collect()
    }
}

fn on_path(tree: &[(Option<usize>, DeclarationId)], from: usize, id: &DeclarationId) -> bool {
    let mut step = Some(from);
    while let Some(at) = step {
        if tree[at].1 == *id {
            return true;
        }
        step = tree[at].0;
    }
    false
}

/// `tree` without the branches that end before a blocked declaration, because
/// of a cycle or of the limit.
fn pruned(
    tree: Vec<(Option<usize>, DeclarationId)>,
    wanted: &BTreeSet<DeclarationId>,
) -> Vec<(Option<usize>, DeclarationId)> {
    let mut kept = tree
        .iter()
        .map(|(_, id)| wanted.contains(id))
        .collect::<Vec<_>>();
    for at in (0..tree.len()).rev() {
        if let (true, Some(caller)) = (kept[at], tree[at].0) {
            kept[caller] = true;
        }
    }
    let mut moved = vec![0; tree.len()];
    let mut rest = Vec::new();
    for (at, (caller, id)) in tree.into_iter().enumerate() {
        if kept[at] {
            moved[at] = rest.len();
            rest.push((caller.map(|caller| moved[caller]), id));
        }
    }
    rest
}

/// The functions that call `id` and that the entry reaches.
fn callers<'a>(
    index: &'a Calls,
    reached: &'a BTreeMap<DeclarationId, Option<DeclarationId>>,
    id: &'a DeclarationId,
) -> impl Iterator<Item = &'a DeclarationId> + 'a {
    let all = index.callers_by_callee().get(id).into_iter().flatten();
    all.filter(move |caller| reached.contains_key(*caller))
}

/// The smallest number of calls, each as caller and callee, without which
/// `root` reaches nothing in `blocked`. Of several such sets it is the one
/// nearest to the blocked declarations. `None` where nothing or `root` itself is
/// blocked, and where more than [`MAX_DETACHED`] calls would be needed.
///
/// This is a minimum cut: each round finds one more path that shares no call
/// with the others, walking from the blocked declarations to their callers.
pub(super) fn detach(
    index: &Calls,
    reached: &BTreeMap<DeclarationId, Option<DeclarationId>>,
    root: &DeclarationId,
    blocked: &BTreeSet<DeclarationId>,
) -> Option<Vec<[String; 2]>> {
    if blocked.is_empty() || blocked.contains(root) {
        return None;
    }
    // The calls, as caller and callee, that a path found so far takes.
    let mut used = BTreeSet::<(&DeclarationId, &DeclarationId)>::new();
    for _ in 0..=MAX_DETACHED {
        let mut from = blocked
            .iter()
            .map(|id| (id, None))
            .collect::<BTreeMap<&DeclarationId, Option<&DeclarationId>>>();
        let mut pending = blocked.iter().collect::<VecDeque<_>>();
        while let Some(at) = pending.pop_front() {
            let free = callers(index, reached, at).filter(|caller| !used.contains(&(*caller, at)));
            let calls = index.calls_by_owner().get(at).into_iter().flatten();
            let undone = calls.filter(|callee| used.contains(&(at, *callee)));
            for next in free.chain(undone) {
                if !from.contains_key(next) {
                    from.insert(next, Some(at));
                    pending.push_back(next);
                }
            }
        }
        if !from.contains_key(root) {
            let mut cut = Vec::new();
            for callee in from.keys() {
                for caller in callers(index, reached, callee) {
                    if !from.contains_key(caller) {
                        cut.push([caller.as_str().to_owned(), callee.as_str().to_owned()]);
                    }
                }
            }
            cut.sort();
            return Some(cut);
        }
        let mut at = root;
        while let Some(Some(before)) = from.get(at).copied() {
            if !used.remove(&(before, at)) {
                used.insert((at, before));
            }
            at = before;
        }
    }
    None
}
