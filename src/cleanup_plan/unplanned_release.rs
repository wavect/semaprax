//! The release order of a refusal for which the plan has no exit.
//!
//! A clone, a literal, `bytes_copy` and a single write cannot fail in the
//! language, so the plan names no failure exit for them. A host or a budget can
//! still refuse them. The order used then is derived here, once for all
//! backends, and only from the plan:
//!
//! 1. Every finalizer vector of the plan keeps its exact relative order.
//! 2. Owners that no vector relates follow the rule by which the plan builds
//!    its vectors: the latest acquisition along the control flow goes first,
//!    and owners inside a variant go after all others.
//!
//! Slot and flag numbers are inventory. They only order the leaves of one
//! acquisition, where they are the declaration order that the plan uses too.
//!
//! Two vectors can contradict each other: a join sorts the variants that are
//! live there, so the same two owners go the other way behind it. Such a
//! function has no common order and none is chosen for it. Each refusal then
//! has its own, in which the nearest complete exit vector decides.
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use super::{
    BlockId, CleanupPlace, CleanupPlan, CleanupTerminator, CleanupTransition, EdgeId,
    ExitContinuation, ExitTarget, FinalizeAction, StatusLane, StorageId,
};
use crate::cleanup::{FieldLivenessShape, LivenessFlagId};
use crate::hir::{DeclarationId, ExpressionId};

struct Leaf {
    action: FinalizeAction,
    in_variant: bool,
}

/// Smallest first. The last member is the index of the leaf.
type Priority = (bool, Reverse<usize>, Reverse<LivenessFlagId>, usize);

impl CleanupPlan {
    /// The plan's own exit for a failure of the operation at `site`.
    pub(crate) fn operation_failure_exit(
        &self,
        site: &ExpressionId,
        resume: Option<BlockId>,
    ) -> Option<&ExitTarget> {
        self.exits.iter().find(|exit| {
            matches!(&exit.continuation, ExitContinuation::ReturnFailure { source }
                if &source.expression == site && source.lane == StatusLane::OperationFailure)
                && self.lexical_block_in_context(resume, exit.from)
        })
    }

    /// Every owned leaf once, in the order in which such a refusal releases the
    /// live ones; the liveness flags skip the others. `None` if vectors of the
    /// plan contradict each other, see `unplanned_release_order_at`.
    pub(crate) fn unplanned_release_order(&self) -> Option<Vec<FinalizeAction>> {
        let boundaries = (self.lexical_control.iter())
            .flat_map(|control| &control.execution_boundaries)
            .map(|boundary| &boundary.finalize_in_order);
        let exits = self.exits.iter().map(|exit| &exit.finalize_in_order);
        self.release_order(exits.chain(boundaries))
    }

    /// The same for a refusal of the expression `site` alone, where the plan
    /// has no common order. `None` if no transition of the plan names `site`.
    pub(crate) fn unplanned_release_order_at(
        &self,
        site: &ExpressionId,
        resume: Option<BlockId>,
    ) -> Option<Vec<FinalizeAction>> {
        let block = self.blocks_forward().into_iter().find(|block| {
            let block = &self.blocks[*block];
            self.lexical_block_in_context(resume, block.id)
                && (block.transitions.iter()).any(|transition| names(transition, site))
        })?;
        let nearest = self.nearest_complete_exit(block);
        self.release_order(nearest.map(|exit| &exit.finalize_in_order).into_iter())
    }

    /// The exit that is fewest joins, then fewest blocks away from `start`, in
    /// either direction. An assignment that gives an owner away and takes it
    /// back reorders it too. Behind one, the vector can differ from the order at
    /// `start`, so no certificate may be derived from it.
    fn nearest_complete_exit(&self, start: usize) -> Option<&ExitTarget> {
        let mut into = vec![Vec::new(); self.blocks.len()];
        for block in 0..self.blocks.len() {
            for next in self.successors(block) {
                into[next].push(block);
            }
        }
        let mut seen = vec![false; self.blocks.len()];
        let mut open = BinaryHeap::from([Reverse((0usize, 0usize, false, start))]);
        while let Some(Reverse((joins, steps, _, block))) = open.pop() {
            if std::mem::replace(&mut seen[block], true) {
                continue;
            }
            if let CleanupTerminator::Exit(exit) = &self.blocks[block].terminator {
                let exit = self.exits.get(exit.0 as usize)?;
                if !exit.finalize_in_order.is_empty()
                    && matches!(
                        exit.continuation,
                        ExitContinuation::ReturnFailure { .. }
                            | ExitContinuation::CommitResult { .. }
                    )
                {
                    return Some(exit);
                }
            }
            for next in self.successors(block) {
                let joins = joins + usize::from(into[next].len() > 1);
                open.push(Reverse((joins, steps + 1, false, next)));
            }
            let joins = joins + usize::from(into[block].len() > 1);
            for previous in &into[block] {
                open.push(Reverse((joins, steps + 1, true, *previous)));
            }
        }
        None
    }

    /// Every owned leaf once: `vectors` exactly, the rest by rule 2. `None` if
    /// the vectors contradict each other.
    fn release_order<'a>(
        &self,
        vectors: impl Iterator<Item = &'a Vec<FinalizeAction>>,
    ) -> Option<Vec<FinalizeAction>> {
        let leaves = self.owned_leaves();
        let acquired = self.first_acquisitions(&leaves);
        let index = (leaves.iter().enumerate())
            .map(|(at, leaf)| (leaf.action.guard_flag, at))
            .collect::<BTreeMap<_, _>>();
        let mut followers = vec![BTreeSet::new(); leaves.len()];
        let mut blockers = vec![0usize; leaves.len()];
        for vector in vectors {
            for pair in vector.windows(2) {
                let first = index.get(&pair[0].guard_flag);
                let (Some(first), Some(then)) = (first, index.get(&pair[1].guard_flag)) else {
                    continue;
                };
                if followers[*first].insert(*then) {
                    blockers[*then] += 1;
                }
            }
        }
        let priority = |at: usize| -> Priority {
            let leaf = &leaves[at];
            let flag = leaf.action.guard_flag;
            (leaf.in_variant, Reverse(acquired[at]), Reverse(flag), at)
        };
        let mut ready = (0..leaves.len())
            .filter(|at| blockers[*at] == 0)
            .map(priority)
            .collect::<BTreeSet<_>>();
        let mut order = Vec::with_capacity(leaves.len());
        while let Some((.., at)) = ready.pop_first() {
            order.push(leaves[at].action.clone());
            for then in &followers[at] {
                blockers[*then] -= 1;
                if blockers[*then] == 0 {
                    ready.insert(priority(*then));
                }
            }
        }
        (order.len() == leaves.len()).then_some(order)
    }

    fn owned_leaves(&self) -> Vec<Leaf> {
        let mut leaves = Vec::new();
        for slot in &self.slots {
            let mut path = Vec::new();
            let shape = &slot.field_liveness_shape;
            collect(&slot.storage, shape, false, &mut path, &mut leaves);
        }
        leaves
    }

    /// The position at which each leaf first becomes an owner, in an order of
    /// the blocks in which every edge leads forward. Owners at entry have 0.
    /// A renewed or appended binding keeps the place it had, as in the plan.
    fn first_acquisitions(&self, leaves: &[Leaf]) -> Vec<usize> {
        let mut by_storage = BTreeMap::<&StorageId, Vec<usize>>::new();
        for (at, leaf) in leaves.iter().enumerate() {
            let storage = &leaf.action.source.storage;
            by_storage.entry(storage).or_default().push(at);
        }
        let mut acquired = vec![0; leaves.len()];
        let entry = &self.entry_state;
        let mut seen = vec![false; leaves.len()];
        let conditional = entry.conditional_owned_parameters.iter();
        let whole = (entry
            .live_owned_parameters
            .iter()
            .map(|place| &place.storage))
        .chain(conditional.map(|parameter| &parameter.storage));
        for at in whole
            .filter_map(|storage| by_storage.get(storage))
            .flatten()
        {
            seen[*at] = true;
        }
        let mut position = 0;
        for block in self.blocks_forward() {
            for transition in &self.blocks[block].transitions {
                let (CleanupTransition::Initialize { destination, .. }
                | CleanupTransition::InitializeVariant { destination, .. }
                | CleanupTransition::Transfer { destination, .. }
                | CleanupTransition::TransferVariant { destination, .. }
                | CleanupTransition::Renew { destination, .. }) = transition
                else {
                    continue;
                };
                position += 1;
                for at in by_storage.get(&destination.storage).into_iter().flatten() {
                    let path = &leaves[*at].action.source.projections;
                    if !seen[*at] && path.starts_with(&destination.projections) {
                        seen[*at] = true;
                        acquired[*at] = position;
                    }
                }
            }
        }
        acquired
    }

    /// Reverse postorder from the entry. The plan has no back edges.
    fn blocks_forward(&self) -> Vec<usize> {
        let mut seen = vec![false; self.blocks.len()];
        let mut order = Vec::with_capacity(self.blocks.len());
        let entry = self.entry.0 as usize;
        let mut open = Vec::new();
        if let Some(first) = seen.get_mut(entry) {
            *first = true;
            open.push((entry, self.successors(entry)));
        }
        while let Some((block, next)) = open.last_mut() {
            let Some(target) = next.pop() else {
                order.push(*block);
                open.pop();
                continue;
            };
            if seen.get(target) == Some(&false) {
                seen[target] = true;
                open.push((target, self.successors(target)));
            }
        }
        order.reverse();
        order
    }

    /// The following blocks, last one first.
    fn successors(&self, block: usize) -> Vec<usize> {
        let exit_edge;
        let edges: &[EdgeId] = match &self.blocks[block].terminator {
            CleanupTerminator::Goto(edge) => std::slice::from_ref(edge),
            CleanupTerminator::Branch(edges) => edges,
            CleanupTerminator::Exit(exit) => {
                match self
                    .exits
                    .get(exit.0 as usize)
                    .map(|exit| &exit.continuation)
                {
                    Some(
                        ExitContinuation::Continue(edge)
                        | ExitContinuation::LoopBreak { edge, .. }
                        | ExitContinuation::FunctionReturn { edge, .. },
                    ) => {
                        exit_edge = *edge;
                        std::slice::from_ref(&exit_edge)
                    }
                    _ => &[],
                }
            }
        };
        (edges.iter().rev())
            .filter_map(|edge| self.edges.get(edge.0 as usize))
            .map(|edge| edge.to.0 as usize)
            .collect()
    }
}

/// Whether `transition` belongs to the evaluation of `site`.
fn names(transition: &CleanupTransition, site: &ExpressionId) -> bool {
    match transition {
        CleanupTransition::Initialize { at, .. }
        | CleanupTransition::InitializeVariant { at, .. }
        | CleanupTransition::CallCommit { call: at, .. } => at == site,
        _ => false,
    }
}

fn collect(
    storage: &StorageId,
    shape: &FieldLivenessShape,
    in_variant: bool,
    path: &mut Vec<DeclarationId>,
    leaves: &mut Vec<Leaf>,
) {
    match shape {
        FieldLivenessShape::NoDrop => {}
        FieldLivenessShape::Leaf { flag, lifecycle } => leaves.push(Leaf {
            action: FinalizeAction {
                source: CleanupPlace {
                    storage: storage.clone(),
                    projections: path.clone(),
                },
                lifecycle_id: lifecycle.clone(),
                guard_flag: *flag,
                active_case: None,
            },
            in_variant,
        }),
        FieldLivenessShape::Record { fields, .. } => {
            for field in fields {
                path.push(field.field.clone());
                collect(storage, &field.shape, in_variant, path, leaves);
                path.pop();
            }
        }
        FieldLivenessShape::Variant { cases, .. } => {
            for case in cases {
                path.push(case.case.clone());
                for field in &case.fields {
                    path.push(field.field.clone());
                    collect(storage, &field.shape, true, path, leaves);
                    path.pop();
                }
                path.pop();
            }
        }
    }
}

#[cfg(test)]
mod tests;
