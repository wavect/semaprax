//! The release order of a refusal for which the plan has no exit.
//!
//! A clone, a literal, `bytes_copy` and a single write cannot fail in the
//! language, so the plan names no failure exit for them. A host or a budget can
//! still refuse them. The order used then is not derived from the plan's shape.
//! It is the state that the plan builder has at that operation, in the finalizer
//! order of an exit there (`build/refusal_states.rs`). The builder runs again for
//! it and must rebuild exactly the plan of the function.
//!
//! One exit serves all refusals of a function if one order holds every vector of
//! the plan and every noted state. Joins and assignments that give an owner away
//! and take it back reorder owners, so a function can have no such order. Each
//! refusal then releases the state noted for it.
//!
//! Two owners that no vector and no state relates are never live together at a
//! refusal. Their place in the shared order follows acquisition, latest first.
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::build::lexical_control::build_noting_refusals;
use super::build::refusal_states::RefusalStates;
use super::{
    BlockId, CleanupPlace, CleanupPlan, CleanupTerminator, CleanupTransition, EdgeId,
    ExitContinuation, ExitTarget, FinalizeAction, StatusLane, StorageId,
};
use crate::cleanup::{FieldLivenessShape, LivenessFlagId};
use crate::diagnostic::Diagnostic;
use crate::hir::{DeclarationId, ExpressionId, ResolvedFunction, ResolvedProgram};

struct Leaf {
    action: FinalizeAction,
    in_variant: bool,
}

/// Smallest first. The last member is the index of the leaf.
type Priority = (bool, Reverse<usize>, Reverse<LivenessFlagId>, usize);

/// The release orders of a function for refusals without a planned exit.
pub(crate) struct RefusalOrders {
    shared: Option<Vec<FinalizeAction>>,
    actions: BTreeMap<LivenessFlagId, FinalizeAction>,
    notes: BTreeMap<ExpressionId, Vec<(BlockId, Vec<LivenessFlagId>)>>,
}

impl RefusalOrders {
    pub(crate) fn of(
        program: &ResolvedProgram,
        function: &ResolvedFunction,
    ) -> Result<Self, Diagnostic> {
        let states = RefusalStates::default();
        let plan = &function.cleanup_plan;
        // A plan with allocation branches is rebuilt with them, or no rebuild
        // would equal it and no refusal in such a function had an order.
        let rebuilt = if plan.schema == super::CLEANUP_PLAN_SCHEMA_V20 {
            let current = super::checked_allocation::Function::for_comparison(program, function);
            super::build::checked_allocation::candidate_noting_refusals(current, &states)?
        } else {
            build_noting_refusals(program, function, &states)?
        };
        if rebuilt != *plan {
            return Err(Diagnostic::io(
                "SPX-H006",
                format!(
                    "cleanup plan: the owners at a refusal in `{}` belong to another plan",
                    function.id
                ),
            ));
        }
        let notes = states.into_notes();
        let orders = notes.values().flatten().map(|(_, order)| order);
        Ok(Self {
            shared: plan.release_order(orders),
            actions: (plan.owned_leaves().into_iter())
                .map(|leaf| (leaf.action.guard_flag, leaf.action))
                .collect(),
            notes,
        })
    }

    /// Every owned leaf once, for the exit that all such refusals share. The
    /// liveness flags skip those that are not live.
    pub(crate) fn shared(&self) -> Option<&[FinalizeAction]> {
        self.shared.as_deref()
    }

    /// Whether the shared order was made with the owners at `site`.
    pub(crate) fn shares(&self, site: &ExpressionId) -> bool {
        self.shared.is_some() && self.notes.contains_key(site)
    }

    /// The owners at the operation `site`. `None` if the builder noted nothing
    /// there, or two different states in the selected context.
    pub(crate) fn at(
        &self,
        plan: &CleanupPlan,
        site: &ExpressionId,
        resume: Option<BlockId>,
    ) -> Option<Vec<FinalizeAction>> {
        let mut orders = (self.notes.get(site)?.iter())
            .filter(|(block, _)| plan.lexical_block_in_context(resume, *block))
            .map(|(_, order)| order);
        let order = orders.next()?;
        if orders.any(|other| other != order) {
            return None;
        }
        (order.iter())
            .map(|flag| self.actions.get(flag).cloned())
            .collect()
    }
}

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

    /// Every owned leaf once, so that the order holds each vector of the plan and
    /// each of `states`. `None` if they contradict each other.
    fn release_order<'a>(
        &self,
        states: impl Iterator<Item = &'a Vec<LivenessFlagId>>,
    ) -> Option<Vec<FinalizeAction>> {
        let boundaries = (self.lexical_control.iter())
            .flat_map(|control| &control.execution_boundaries)
            .map(|boundary| &boundary.finalize_in_order);
        let exits = self.exits.iter().map(|exit| &exit.finalize_in_order);
        let planned = (exits.chain(boundaries))
            .map(|vector| (vector.iter().map(|action| action.guard_flag)).collect::<Vec<_>>());
        let leaves = self.owned_leaves();
        let acquired = self.first_acquisitions(&leaves);
        let index = (leaves.iter().enumerate())
            .map(|(at, leaf)| (leaf.action.guard_flag, at))
            .collect::<BTreeMap<_, _>>();
        let mut followers = vec![BTreeSet::new(); leaves.len()];
        let mut blockers = vec![0usize; leaves.len()];
        for vector in planned.map(Cow::Owned).chain(states.map(Cow::Borrowed)) {
            for pair in vector.windows(2) {
                let (Some(first), Some(then)) = (index.get(&pair[0]), index.get(&pair[1])) else {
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
