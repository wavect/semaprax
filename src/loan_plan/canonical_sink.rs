//! Private independently rebuilt rows, consumed once by the canonical receiver.
//! The attachment is compared only; it never selects storage or derived rows.
pub(crate) use super::paid_materialize::ordered_union::merge;
#[cfg(test)]
pub(crate) use super::paid_materialize::with_materializer_stage;
use super::*;
use crate::bounded_output::cfg_reservation::{CfgReservation, Refused};

pub(crate) struct Source<'hir, 'payer> {
    owner: &'payer CfgReservation,
    program: &'hir ResolvedProgram,
    function: &'hir ResolvedFunction,
    cfg: Cfg<'hir>,
    drafts: Vec<PaidDraft>,
    edge_live: Vec<Vec<LoanId>>,
    events: Events,
}

// Each loan has one start and at most one termination per CFG edge.
// Nine low bits include 256. The upper 23 include 256 * 4096, even if
// every edge terminates every loan at the same destination.
pub(crate) const KILL: u32 = 1 << 9;
const _: () = {
    assert!(MAX_LOANS_PER_FUNCTION_V1 < KILL as usize);
    assert!(MAX_LOANS_PER_FUNCTION_V1 * MAX_LOAN_EDGES_V1 <= (u32::MAX / KILL) as usize);
};

pub(crate) enum Events {
    Counts(Vec<u32>),
    #[cfg(test)]
    Dense(Vec<Vec<LoanId>>, Vec<Vec<LoanId>>),
}

/// One borrowed whole-CFG descriptor, not a per-endpoint callback or output row.
pub(crate) struct Parts<'a> {
    pub(crate) points: &'a [LoanProgramPoint],
    pub(crate) edges: &'a [(u16, u16)],
    pub(crate) live: &'a [Vec<LoanId>],
    pub(crate) events: &'a Events,
    pub(crate) successors: &'a [u16],
    pub(crate) predecessor_offsets: &'a [u16],
    pub(crate) predecessors: &'a [u16],
}
pub(crate) struct LoanView<'a> {
    pub(crate) id: LoanId,
    pub(crate) site: &'a ExpressionId,
    pub(crate) cause: &'a LoanCause,
    pub(crate) phase: LoanPointPhase,
}

// Actual new terminal call tuple, distinct from Source ownership/drop.
type EmitArgs<'a, 'p, F> = (
    Cfg<'a>,
    Vec<PaidDraft>,
    Vec<Option<LoanId>>,
    Vec<Vec<LoanId>>,
    Vec<Vec<u16>>,
    &'p CfgReservation,
    &'a ResolvedProgram,
    &'a ResolvedFunction,
    F,
);

/// Cold gateway pays its own checked arithmetic and every receiver transport
/// before the receiver or Source is constructed. These are additional roles;
/// no removed endpoint backing is treated as a call/Result credit.
pub(super) fn acquire<F>(payer: &CfgReservation) -> Result<(), Refused> {
    // Retain the complete previous Source and Parts transport banks, including
    // both dense directories and both borrowed slices on the compact path.
    const SOURCE_SPARE: usize =
        2 * std::mem::size_of::<Vec<Vec<LoanId>>>() - std::mem::size_of::<Events>();
    const PARTS_SPARE: usize =
        2 * std::mem::size_of::<&[Vec<LoanId>]>() - std::mem::size_of::<&Events>();
    payer.reserve(
        // New exact-program/function/ledger check call tuple and returned bool,
        // plus the three pointer comparisons inside it, before any arguments.
        2 * std::mem::size_of::<(
            &Source<'_, '_>,
            &ResolvedProgram,
            &ResolvedFunction,
            &CfgReservation,
        )>() + 2 * std::mem::size_of::<bool>()
            + 2 * std::mem::size_of::<(*const ResolvedProgram, *const ResolvedProgram)>()
            + 2 * std::mem::size_of::<(*const ResolvedFunction, *const ResolvedFunction)>()
            + 2 * std::mem::size_of::<(*const CfgReservation, *const CfgReservation)>()
            + 6 * std::mem::size_of::<bool>()
            + 2 * std::mem::size_of::<(&mut Source<'_, '_>, &mut Vec<Place>)>()
            + 2 * std::mem::size_of::<std::slice::IterMut<'_, PaidDraft>>()
            + 2 * std::mem::size_of::<Result<(), Diagnostic>>()
            + 2 * std::mem::size_of::<EmitArgs<'_, '_, F>>()
            + 8 * std::mem::size_of::<&Source<'_, '_>>()
            + 12 * std::mem::size_of::<usize>()
            + 4 * std::mem::size_of::<Option<usize>>()
            + 8 * std::mem::size_of::<Result<(), Diagnostic>>()
            + 8 * std::mem::size_of::<Result<(), Refused>>()
            + 8 * std::mem::size_of::<F>()
            + 8 * std::mem::size_of::<&CfgReservation>()
            + 4 * (std::mem::size_of::<Source<'_, '_>>() + SOURCE_SPARE)
            + 4 * (std::mem::size_of::<Parts<'_>>() + PARTS_SPARE)
            + 8 * std::mem::size_of::<bool>(),
    )
}

impl Source<'_, '_> {
    pub(crate) fn is_current(
        &self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        owner: &CfgReservation,
    ) -> bool {
        std::ptr::eq(self.program, program)
            && std::ptr::eq(self.function, function)
            && std::ptr::eq(self.owner, owner)
            && owner.reserve(0).is_ok()
    }
    pub(crate) fn loan_count(&self) -> usize {
        self.drafts.len()
    }
    pub(crate) fn loan(&self, index: usize) -> LoanView<'_> {
        let draft = &self.drafts[index];
        LoanView {
            id: LoanId(index as u16),
            site: &draft.site,
            cause: &draft.cause,
            phase: self.cfg.points[draft.start as usize].phase,
        }
    }
    pub(crate) fn parts(&self) -> Parts<'_> {
        let (successors, predecessor_offsets, predecessors) = self.cfg.adjacency.borrowed_parts();
        Parts {
            points: &self.cfg.points,
            edges: &self.cfg.edges,
            live: &self.edge_live,
            events: &self.events,
            successors,
            predecessor_offsets,
            predecessors,
        }
    }
    pub(crate) fn move_origins(&mut self, output: &mut Vec<Place>) -> Result<(), Diagnostic> {
        self.owner.reserve(0).map_err(|_| storage::marker())?;
        // Move the projection backing through the existing draft slot. The
        // root handle is shared; cloning it does not create new heap backing.
        // No complete draft or Option<PaidDraft> crosses a drain boundary.
        for draft in &mut self.drafts {
            output.push(Place {
                root: draft.origin.root.clone(),
                projections: std::mem::take(&mut draft.origin.projections),
            });
        }
        Ok(())
    }
}

// Two count-vector transports plus setup, tag, access and Drop controls.
// The existing two borrowed slice roles per endpoint cover the two length
// operands in append_source. Keep their full charge and all old loop fees.
// Add the packed load and both quotient/remainder results for every point,
// including any absent endpoint. The CFG length is independently capped.
const LENGTHS: usize = 3 * std::mem::size_of::<u32>();
const COUNT_SETUP: usize = 2 * std::mem::size_of::<Vec<u32>>()
    + 4 * std::mem::size_of::<&Events>()
    + 8 * std::mem::size_of::<usize>()
    + 8 * std::mem::size_of::<bool>();
// One event replaces a push. Count both sides of the endpoint and ID
// lookups, expected ID, ordinal, checked references and count update.
const EVENT: usize = 2 * std::mem::size_of::<Option<&LoanEndpoint>>()
    + 2 * std::mem::size_of::<Option<&LoanId>>()
    + 2 * std::mem::size_of::<&[LoanId]>()
    + 2 * std::mem::size_of::<&mut u32>()
    + 4 * std::mem::size_of::<usize>()
    + 4 * std::mem::size_of::<u32>()
    + 2 * std::mem::size_of::<LoanId>()
    + 4 * std::mem::size_of::<bool>();

macro_rules! observe {
    ($counts:ident, $attached:ident, $matched:ident, $node:ident, $index:ident, $field:ident, $step:expr, $op:tt) => {{
        let count = &mut $counts[$node];
        let ordinal = (*count $op KILL) as usize;
        $matched &= $attached
            .endpoints
            .get($node)
            .and_then(|row| row.$field.get(ordinal))
            == Some(&LoanId($index as u16));
        *count += $step;
    }};
}

#[cfg(test)]
thread_local! { static DENSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
pub(crate) fn with_dense<T>(operation: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            DENSE.set(self.0);
        }
    }
    let _reset = Reset(DENSE.replace(true));
    operation()
}

#[allow(
    clippy::too_many_arguments,
    reason = "The independent terminal producer transfers its exact original inventories and one paid receiving closure."
)]
pub(super) fn emit<'a, 'p, F>(
    cfg: Cfg<'a>,
    drafts: Vec<PaidDraft>,
    parents: Vec<Option<LoanId>>,
    edge_live: Vec<Vec<LoanId>>,
    termination_edges: Vec<Vec<u16>>,
    payer: &'p CfgReservation,
    program: &'a ResolvedProgram,
    function: &'a ResolvedFunction,
    receive: F,
) -> Result<(), Diagnostic>
where
    F: FnOnce(Option<&mut Source<'a, 'p>>, bool) -> Result<(), Diagnostic>,
{
    payer.reserve(0).map_err(|_| storage::marker())?;
    // The identity probe receives one LoanView. Origin publication keeps the
    // draft in place and moves its projections through the borrowed slot.
    let loan_roles = 4 * std::mem::size_of::<LoanView<'_>>()
        + 2 * std::mem::size_of::<(&Source<'_, '_>, usize)>()
        + 12 * std::mem::size_of::<usize>()
        + 4 * std::mem::size_of::<Option<&mut PaidDraft>>()
        + 4 * std::mem::size_of::<&mut Vec<crate::hir::PlaceProjection>>()
        + 4 * std::mem::size_of::<Vec<crate::hir::PlaceProjection>>()
        + 4 * std::mem::size_of::<Place>()
        + 16 * std::mem::size_of::<usize>()
        + 16 * std::mem::size_of::<bool>()
        + 8 * std::mem::size_of::<Option<&LoanProgramPoint>>()
        + 2 * std::mem::size_of::<&[LoanProgramPoint]>();
    let bytes = loan_roles.checked_mul(drafts.len()).ok_or_else(|| {
        let _ = payer.arithmetic();
        storage::marker()
    })?;
    payer.reserve(bytes).map_err(|_| storage::marker())?;
    // The endpoint receiver uses two borrowed row slots. Multiple edges
    // still take the original ordered merge with its full payment.
    let endpoint_roles = 16 * std::mem::size_of::<bool>()
        + 4 * std::mem::size_of::<usize>()
        + 2 * std::mem::size_of::<Option<&LoanEndpoint>>()
        + 2 * std::mem::size_of::<&[LoanId]>();
    let edge_roles = 8 * std::mem::size_of::<bool>() + 2 * std::mem::size_of::<Option<&LoanEdge>>();
    let bytes = endpoint_roles
        .checked_mul(cfg.points.len())
        .and_then(|bytes| {
            edge_roles
                .checked_mul(cfg.edges.len())
                .and_then(|edges| bytes.checked_add(edges))
        })
        .ok_or_else(|| {
            let _ = payer.arithmetic();
            storage::marker()
        })?;
    payer.reserve(bytes).map_err(|_| storage::marker())?;
    // Attachment contents select no storage, work or diagnostic frontier.
    let schema = if cfg
        .expressions
        .iter()
        .any(|e| matches!(e.kind, ResolvedExprKind::LexicalExit { .. }))
    {
        LOAN_PLAN_SCHEMA_V3
    } else if drafts.iter().any(|d| d.cause == LoanCause::TraversalFreeze) {
        LOAN_PLAN_SCHEMA_V2
    } else {
        LOAN_PLAN_SCHEMA_V1
    };
    let attached = &function.loan_plan;
    let mut matched = attached.schema == schema;
    matched &= attached.loans.len() == drafts.len();
    matched &= attached.endpoints.len() == cfg.points.len();
    matched &= attached.edges.len() == cfg.edges.len();
    for (index, draft) in drafts.iter().enumerate() {
        let end_edges = &termination_edges[index];
        if end_edges.is_empty() {
            return Err(error("loan has no bounded CFG termination edge"));
        }
        let start = &cfg.points[draft.start as usize];
        let attached_ends = if let Some(loan) = attached.loans.get(index) {
            matched &= loan.id == LoanId(index as u16);
            matched &= loan.site == draft.site;
            matched &= loan.origin == draft.origin;
            matched &= loan.parent == parents[index];
            matched &= loan.start == *start;
            matched &= loan.end_edges == *end_edges;
            matched &= loan.cause == draft.cause;
            loan.ends.as_slice()
        } else {
            matched = false;
            &[]
        };
        // Walk the complete independently derived termination sequence even
        // when the attachment omits this loan. The slice is comparison only.
        let mut previous = None;
        let mut ordinal = 0usize;
        for edge in end_edges {
            let point = &cfg.points[cfg.edges[*edge as usize].1 as usize];
            if previous != Some(point) {
                matched &= attached_ends.get(ordinal) == Some(point);
                ordinal += 1;
            }
            previous = Some(point);
        }
        matched &= attached_ends.len() == ordinal;
    }
    payer
        .reserve(2 * std::mem::size_of::<Vec<Vec<LoanId>>>())
        .map_err(|_| storage::marker())?;
    // The full old pair of Vec headers remains paid above. Keep the prior
    // producer executable with its original pushes and allocation order.
    let events = 'events: {
        #[cfg(test)]
        if DENSE.get() {
            let mut starts = storage::filled(cfg.points.len(), Vec::<LoanId>::new(), Some(payer))?;
            let mut kills = storage::filled(cfg.points.len(), Vec::<LoanId>::new(), Some(payer))?;
            for (index, draft) in drafts.iter().enumerate() {
                let start = &cfg.points[draft.start as usize];
                let end_edges = &termination_edges[index];
                storage::push(
                    &mut starts[*cfg.nodes.get(start).expect("start point retained") as usize],
                    LoanId(index as u16),
                    Some(payer),
                )?;
                for edge in end_edges {
                    storage::push(
                        &mut kills[cfg.edges[*edge as usize].1 as usize],
                        LoanId(index as u16),
                        Some(payer),
                    )?;
                }
            }
            break 'events Events::Dense(starts, kills);
        }
        // The same outer and inner producer walks and point lookups survive.
        // Prepay the replacement count buffer's formation, publication and
        // Drop, and each indexed comparison before forming its operands.
        payer
            .reserve(COUNT_SETUP + LENGTHS * cfg.points.len())
            .map_err(|_| storage::marker())?;
        let mut counts = storage::filled(cfg.points.len(), 0u32, Some(payer))?;
        for (index, draft) in drafts.iter().enumerate() {
            let start = &cfg.points[draft.start as usize];
            let end_edges = &termination_edges[index];
            payer.reserve(EVENT).map_err(|_| storage::marker())?;
            let node = *cfg.nodes.get(start).expect("start point retained") as usize;
            observe!(counts, attached, matched, node, index, starts, 1, %);
            for edge in end_edges {
                payer.reserve(EVENT).map_err(|_| storage::marker())?;
                let node = cfg.edges[*edge as usize].1 as usize;
                observe!(counts, attached, matched, node, index, kills, KILL, /);
            }
        }
        break 'events Events::Counts(counts);
    };
    // Every retained draft origin comes from clone_place's exact vector or
    // funded::resolve's exact count allocation (which rejects excess capacity).
    // This source does not admit arbitrary externally constructed Drafts.
    // Captured owner is rechecked immediately before handing over the only
    // mutable Source loan. Attachment mismatch does not change this handoff.
    payer.reserve(0).map_err(|_| storage::marker())?;
    let mut source = Source {
        owner: payer,
        program,
        function,
        cfg,
        drafts,
        edge_live,
        events,
    };
    receive(Some(&mut source), matched)
}

#[cfg(test)]
pub(crate) fn with_work_limit<T>(limit: usize, operation: impl FnOnce() -> T) -> T {
    funded_flat::with_inventory_work_limit(limit, operation)
}

#[cfg(test)]
mod ordinal_tests;
