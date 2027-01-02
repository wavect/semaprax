//! Bounded call routes for refusals observed by a profile emitter.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::{shortest_paths, Calls, Closures, PersistentCallIndex, Routes, MAX_SEGMENTS};
use crate::hir::{DeclarationId, ResolvedProgram};

/// Routes from each published entry to observed declaration refusals.
/// A missing entry or refusal identity makes the result incomplete; it cannot
/// establish that any refusal is unreachable from all published entries.
pub(crate) fn routes(
    program: &ResolvedProgram,
    entries: &[&str],
    selected: Option<&str>,
    blocked: &BTreeSet<DeclarationId>,
    limit: usize,
) -> Option<Value> {
    let index = PersistentCallIndex::build(program).ok()?;
    let closures = Closures::collect(program);
    let known = program
        .functions
        .iter()
        .map(|f| &f.id)
        .chain(program.function_templates.iter().map(|f| &f.id))
        .collect::<BTreeSet<_>>();
    let wanted = blocked
        .iter()
        .filter(|id| known.contains(id))
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut complete = wanted.len() == blocked.len();
    let mut reach_complete = complete;
    let mut all_reached = BTreeSet::new();
    let mut ordered = entries.to_vec();
    ordered.sort_by_key(|entry| Some(*entry) != selected);
    let count = ordered.len();
    let budget = limit.min(MAX_SEGMENTS);
    let mut roots = Vec::with_capacity(count);
    for (number, entry) in ordered.into_iter().enumerate() {
        let root = DeclarationId::new_unfunded_borrowed(entry);
        if !known.contains(&root) {
            complete = false;
            reach_complete = false;
            roots.push(json!({"entry": entry, "selected": Some(entry) == selected, "segments": [], "complete": false}));
            continue;
        }
        let mut calls = Calls::new(&index);
        let reached = shortest_paths(&calls, &root);
        closures.link(program, &mut calls, &reached);
        let reached = shortest_paths(&calls, &root);
        all_reached.extend(
            wanted
                .iter()
                .filter(|id| reached.contains_key(*id))
                .cloned(),
        );
        let reached_wanted = wanted
            .iter()
            .filter(|id| reached.contains_key(*id))
            .cloned()
            .collect();
        // Fixed shares bound the search itself, including branches later pruned.
        let share = budget / count + usize::from(number < budget % count);
        let traced = Routes::trace(&calls, &root, &reached_wanted, share);
        let segments = traced.segments();
        let root_complete = traced.complete && wanted.len() == blocked.len();
        complete &= root_complete;
        roots.push(json!({"entry": entry, "selected": Some(entry) == selected, "segments": segments, "complete": root_complete}));
    }
    let unreached = if reach_complete {
        wanted
            .difference(&all_reached)
            .map(|id| id.as_str())
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    Some(
        json!({"complete": complete, "roots": roots, "reach_complete": reach_complete, "unreached": unreached}),
    )
}
