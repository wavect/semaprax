//! Full old/current logical work and actual receiving-to-last-Drop controls.
use super::super::super::{
    boundary_tests, build_cfg, cfg_directory, funded_flat, saved_planner, storage, work,
    Diagnostic, LoanId, OwnershipMode, Place, ResolvedExprKind, ResolvedStatement, ResolvedType,
    WorkCounter, MAX_LOAN_PLAN_WORK_V1,
};
use super::{edge_liveness, live_nodes_with_pending, size_of, CfgReservation, Nodes};
use crate::bounded_output::{active_remaining, with_limit_usage, with_limit_usage_refusal};
use crate::test_allocation_observer::{current_metrics, measure};

fn physical(
    limit: usize,
    checkpoints: &mut [usize; 16],
) -> (
    (bool, crate::test_allocation_observer::Metrics),
    bool,
    usize,
    Option<crate::bounded_output::ReservationRefusal>,
) {
    with_limit_usage_refusal(limit, || {
        measure(|| {
            let payer = match CfgReservation::acquire() {
                Ok(payer) => payer,
                Err(_) => return false,
            };
            let result = (|| {
                checkpoints[0] = limit - active_remaining().unwrap();
                let mut nodes = Nodes::new(65, &payer)?;
                checkpoints[1] = limit - active_remaining().unwrap();
                for (index, key) in [0, 64, 65, 4095, u16::MAX, 64].into_iter().enumerate() {
                    assert_eq!(nodes.insert(key, &payer)?, index != 5);
                    checkpoints[index + 2] = limit - active_remaining().unwrap();
                    assert!(nodes.contains(&key));
                }
                assert_eq!(nodes.len(), 5);
                assert!(nodes.values(&payer)?.eq([0, 64, 65, 4095, u16::MAX]));
                checkpoints[8] = limit - active_remaining().unwrap();
                assert!(nodes.remove(&65, &payer)?);
                assert!(!nodes.remove(&65, &payer)?);
                let values = nodes.into_vec(&payer)?;
                assert_eq!(values, [0, 64, 4095, u16::MAX]);
                checkpoints[9] = limit - active_remaining().unwrap();
                drop(values);
                Ok::<_, Diagnostic>(())
            })();
            if result.is_err() {
                let first = payer
                    .first()
                    .expect("positive receiver has only physical refusal");
                let before = current_metrics();
                assert_eq!(payer.reserve(0), Err(first));
                assert_eq!(payer.reserve(1), Err(first));
                assert!(Nodes::new(65, &payer).is_err());
                assert_eq!(current_metrics().allocated, before.allocated);
            }
            let success = result.is_ok();
            drop(result);
            drop(payer);
            success
        })
    })
}
#[test]
fn dense_live_keys_keep_full_u16_order_growth_and_each_receiving_refusal_through_drop() {
    let mut checkpoints = [0; 16];
    let ((ok, actual), refused, exact, first) = physical(usize::MAX, &mut checkpoints);
    assert!(ok && !refused && first.is_none());
    assert!(!actual.invalid && actual.live == 0 && actual.allocated == actual.freed);
    assert!(actual.allocated <= exact && actual.highwater <= exact);
    let mut frontiers = checkpoints[..10].to_vec();
    // Actual growth backing is a separate reservation after the Vec/result
    // receiver fee: exercise both sides of all three real allocations.
    frontiers.extend([
        checkpoints[2] - 2 * size_of::<u64>(),
        checkpoints[5] - 64 * size_of::<u64>(),
        checkpoints[6] - 1024 * size_of::<u64>(),
    ]);
    frontiers.extend([0, exact]);
    for frontier in frontiers {
        for limit in [frontier.saturating_sub(1), frontier] {
            let ((ok, observed), refused, used, first) = physical(limit, &mut [0; 16]);
            assert_eq!(ok, limit >= exact);
            assert_eq!(refused, !ok);
            assert_eq!(first.is_some(), !ok);
            assert!(
                !observed.invalid && observed.live == 0 && observed.allocated == observed.freed
            );
            assert!(observed.allocated <= used && observed.highwater <= used);
            if limit == 0 {
                assert_eq!(observed.allocated, 0);
            }
        }
    }
}
#[test]
fn dense_live_foreign_then_restored_owner_cannot_publish_or_allocate() {
    for cached in [false, true] {
        let (((), observed), refused, _, first) = with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                let payer = CfgReservation::acquire().unwrap();
                let mut nodes = Nodes::new(4096, &payer).unwrap();
                if cached {
                    assert!(nodes.insert(63, &payer).unwrap());
                }
                let len = nodes.len();
                let pointer = nodes.words.as_ptr();
                let (_, child_refused, child_paid, _) =
                    with_limit_usage_refusal(usize::MAX, || {
                        // The nested test ledger is constructed before this closure.
                        // Its construction and Drop remain in the whole observer.
                        let before = current_metrics().allocated;
                        assert!(nodes.insert(64, &payer).is_err());
                        assert_eq!(current_metrics().allocated, before);
                    });
                assert!(!child_refused);
                assert_eq!(child_paid, 0);
                assert_eq!(
                    payer.first(),
                    Some(crate::bounded_output::cfg_reservation::Refused::Detached)
                );
                let before = current_metrics().allocated;
                assert!(nodes.insert(u16::MAX, &payer).is_err());
                assert!(nodes.remove(&63, &payer).is_err());
                assert!(nodes.values(&payer).is_err());
                assert_eq!(nodes.len(), len);
                assert_eq!(nodes.words.as_ptr(), pointer);
                assert!(!nodes.contains(&64));
                assert_eq!(current_metrics().allocated, before);
                drop(nodes);
                drop(payer);
            })
        });
        assert!(refused && first.is_some());
        assert!(!observed.invalid && observed.live == 0 && observed.allocated == observed.freed);
    }
}
#[test]
fn dense_liveness_preserves_full_old_rows_edges_and_every_checked_work_frontier() {
    for count in [1, 3, 17] {
        let (program, index) = boundary_tests::fixture_with_uses(count, true);
        let function = &program.functions[index];
        let ((), refused, _) = with_limit_usage(usize::MAX, || {
            let payer = CfgReservation::acquire().unwrap();
            let mut setup = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
            setup.allocation = Some(&payer);
            let cfg = build_cfg(function, &mut setup).unwrap();
            let reachable = work::Reachability::build(&cfg, [0].into_iter(), &mut setup).unwrap();
            let mut seeds = cfg_directory::Set::new(&payer).unwrap();
            for node in 0..cfg.points.len() {
                cfg_directory::set_insert(&mut seeds, node as u16, Some(&payer)).unwrap();
            }
            let mut full = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
            full.allocation = Some(&payer);
            let expected = super::super::live_nodes_with_pending(
                &cfg,
                LoanId(0),
                0,
                &seeds,
                &reachable,
                &mut full,
                &mut Vec::new(),
            )
            .unwrap();
            let expected = expected.into_vec(&payer).unwrap();
            for limit in 0..=full.used {
                let mut old = WorkCounter::new(limit);
                old.allocation = Some(&payer);
                let mut current = WorkCounter::new(limit);
                current.allocation = Some(&payer);
                let old_result = super::super::live_nodes_with_pending(
                    &cfg,
                    LoanId(0),
                    0,
                    &seeds,
                    &reachable,
                    &mut old,
                    &mut Vec::new(),
                )
                .map(|set| set.into_vec(&payer).unwrap());
                let current_result = live_nodes_with_pending(
                    &cfg,
                    LoanId(0),
                    0,
                    &seeds,
                    &reachable,
                    &mut current,
                    &mut Vec::new(),
                )
                .map(|set| set.into_vec(&payer).unwrap());
                assert_eq!(old.used, current.used);
                assert_eq!(old_result, current_result);
                if let Ok(rows) = current_result {
                    assert_eq!(rows, expected);
                }
            }
            let mut old_work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
            old_work.allocation = Some(&payer);
            let mut current_work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
            current_work.allocation = Some(&payer);
            let old = super::super::live_nodes_with_pending(
                &cfg,
                LoanId(0),
                0,
                &seeds,
                &reachable,
                &mut old_work,
                &mut Vec::new(),
            )
            .unwrap();
            let current = live_nodes_with_pending(
                &cfg,
                LoanId(0),
                0,
                &seeds,
                &reachable,
                &mut current_work,
                &mut Vec::new(),
            )
            .unwrap();
            assert_eq!(old_work.used, current_work.used);
            let old_live = [old];
            let current_live = [current];
            let mut full_edges = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
            full_edges.allocation = Some(&payer);
            let expected_edges =
                super::super::edge_liveness(&cfg, &old_live, &mut full_edges).unwrap();
            for limit in 0..=full_edges.used {
                let mut old = WorkCounter::new(limit);
                old.allocation = Some(&payer);
                let mut current = WorkCounter::new(limit);
                current.allocation = Some(&payer);
                let old_result = super::super::edge_liveness(&cfg, &old_live, &mut old);
                let current_result = edge_liveness(&cfg, &current_live, &mut current);
                assert_eq!(old.used, current.used);
                assert_eq!(old_result, current_result);
                if let Ok(rows) = current_result {
                    assert_eq!(rows, expected_edges);
                }
            }
            assert!(payer.first().is_none());
        });
        assert!(!refused);
    }
}

#[test]
fn dense_complete_plans_and_late_full_diagnostics_keep_old_constructor_and_last_drop() {
    for hostile in [false, true] {
        let (mut program, index) = boundary_tests::fixture_with_uses(3, true);
        if hostile {
            let expected = saved_planner::build_plan(&program, &program.functions[index]).unwrap();
            let owned = expected.loans[0].origin.root.clone();
            let ResolvedExprKind::Block { statements, .. } =
                &mut program.functions[index].body.kind
            else {
                panic!("unchanged boundary block")
            };
            let ResolvedStatement::Let { value, .. } = &mut statements[4] else {
                panic!("first retained use")
            };
            value.kind = ResolvedExprKind::Place(Place {
                root: owned,
                projections: Vec::new(),
            });
            value.ty = ResolvedType::Bytes;
            value.ownership = OwnershipMode::Own;
        }
        let function = &program.functions[index];
        let expected = saved_planner::build_plan(&program, function);
        assert_eq!(expected.is_err(), hostile);
        let run = |limit| {
            with_limit_usage_refusal(limit, || {
                measure(|| {
                    let payer = match CfgReservation::acquire() {
                        Ok(payer) => payer,
                        Err(_) => return false,
                    };
                    // Full old receiver remains inside the SAME observed owner as the
                    // ordinary current caller, including both result comparisons/Drop.
                    let old = super::super::funded_before::build(&program, function, &payer);
                    let current = funded_flat::build(&program, function, &payer);
                    let success = match (&old, &current) {
                        (Ok(old), Ok(current)) => {
                            assert!(!hostile);
                            assert_eq!(old, current);
                            assert_eq!(current, expected.as_ref().unwrap());
                            true
                        }
                        (
                            Err(storage::PlannerError::Semantic(old)),
                            Err(storage::PlannerError::Semantic(current)),
                        ) => {
                            assert!(hostile);
                            assert_eq!(old, current);
                            assert_eq!(current, expected.as_ref().unwrap_err());
                            assert_eq!(
                                current.message,
                                "move, mutation, or transfer overlaps an active shared loan"
                            );
                            assert!(current.span.is_some() && current.help.is_some());
                            true
                        }
                        _ => {
                            let first = payer
                                .first()
                                .expect("only physical short receiver may differ");
                            let at = current_metrics().allocated;
                            assert_eq!(payer.reserve(0), Err(first));
                            assert!(
                                matches!(funded_flat::build(&program, function, &payer), Err(storage::PlannerError::Physical(repeated)) if repeated == first)
                            );
                            assert_eq!(current_metrics().allocated, at);
                            false
                        }
                    };
                    drop(old);
                    drop(current);
                    drop(payer);
                    success
                })
            })
        };
        let ((ok, observed), refused, exact, first) = run(usize::MAX);
        assert!(ok && !refused && first.is_none());
        assert!(!observed.invalid && observed.live == 0 && observed.allocated == observed.freed);
        assert!(observed.allocated <= exact && observed.highwater <= exact);
        for limit in [0, exact - 1, exact] {
            let ((ok, observed), refused, used, first) = run(limit);
            assert_eq!(ok, limit == exact);
            assert_eq!(refused, !ok);
            assert_eq!(first.is_some(), !ok);
            assert!(
                !observed.invalid && observed.live == 0 && observed.allocated == observed.freed
            );
            assert!(observed.allocated <= used && observed.highwater <= used);
            if limit == 0 {
                assert_eq!(observed.allocated, 0);
            }
        }
    }
}

// #3337: one invocation on prebuilt dense live sets, through publication of
// the ordered LoanEdge rows. No endpoint unions, terminal repair/recomputation,
// canonical sink, retained sidecar, application or admission claim.
mod masks {
    use super::*;
    use crate::bounded_output::cfg_reservation::Refused;
    use crate::bounded_output::set_active_floor;
    use crate::loan_plan::{adjacency, charge, compact_ids, Cfg, LoanEdge};
    use crate::test_allocation_observer::Metrics;

    type Rows = (Vec<LoanEdge>, Vec<Vec<u16>>);

    // Price incremental controls in addition to the unchanged funded backing
    // calls. A reservation turn includes the actual and formal owner/size,
    // refusal and mapped result. Preserve the old row and iterator roles even
    // where the mask is smaller. These conservative charges are not heap bytes.
    type Turn = (
        [&'static CfgReservation; 2],
        [usize; 2],
        [Result<(), Refused>; 2],
        [Result<(), Diagnostic>; 2],
    );
    type Select = (Turn, [usize; 2], [bool; 2]);
    type Setup = (
        [Turn; 2],
        [Vec<u32>; 2],
        Result<Vec<u32>, Diagnostic>,
        [std::vec::IntoIter<u32>; 2],
        [usize; 2],
    );
    // Mask, empty test, and count. Publication reuses the old edge zip,
    // LoanEdge construction and checked Box conversion.
    type Edge = ([u32; 2], [bool; 2]);
    // New nonempty output acquisition (including its fallible Vec), count
    // and capacity. The Vec header itself is charged by cfg_directory::vector.
    type Output = (Turn, Result<Vec<LoanId>, Diagnostic>, [usize; 2]);
    // Shift, union, trailing bit, clear-lowest-bit operands, ID and tests.
    // Replace storage::push's per-ID reserve(0) with this positive turn.
    type Member = ([u32; 6], [LoanId; 2], [bool; 2]);

    fn publish(
        cfg: &Cfg<'_>,
        live: &[Nodes],
        work: &mut WorkCounter<'_>,
        candidate: bool,
    ) -> Result<Rows, Diagnostic> {
        let payer = work.allocation.ok_or_else(storage::marker)?;
        if candidate {
            payer
                .reserve(size_of::<Select>())
                .map_err(|_| storage::marker())?;
        }
        if !candidate || live.len() > u32::BITS as usize {
            // Actual shipping producer and the edge loop in paid_materialize.
            let (rows, ends) = edge_liveness(cfg, live, work)?;
            let mut edges = cfg_directory::vector(cfg.edges.len(), payer)?;
            for ((from, to), row) in cfg.edges.iter().zip(rows) {
                edges.push(LoanEdge {
                    from: *from,
                    to: *to,
                    live: compact_ids::from_vec_paid(row, payer)?,
                });
            }
            return Ok((edges, ends));
        }

        payer
            .reserve(size_of::<Setup>())
            .map_err(|_| storage::marker())?;
        payer
            .array::<Edge>(cfg.edges.len())
            .map_err(|_| storage::marker())?;
        let mut masks = storage::filled(cfg.edges.len(), 0u32, Some(payer))?;
        let mut ends = storage::filled(live.len(), Vec::<u16>::new(), Some(payer))?;
        for (loan, nodes) in live.iter().enumerate() {
            for from in nodes.values(payer)? {
                for edge in cfg.successor_edges(from as usize) {
                    charge(work)?;
                    let (_, to) = cfg.edges[edge as usize];
                    if nodes.contains(&to) {
                        payer
                            .reserve(size_of::<Member>())
                            .map_err(|_| storage::marker())?;
                        masks[edge as usize] |= 1u32 << loan;
                    } else {
                        storage::push(&mut ends[loan], edge, Some(payer))?;
                    }
                }
            }
        }
        let mut edges = cfg_directory::vector(cfg.edges.len(), payer)?;
        for ((from, to), mut bits) in cfg.edges.iter().zip(masks) {
            // Keep every original checked visit. Count the new row inspection
            // and every output iteration too, without raising the work ceiling.
            charge(work)?;
            let row: Box<[LoanId]> = if bits == 0 {
                payer.reserve(0).map_err(|_| storage::marker())?;
                Box::new([])
            } else {
                payer
                    .reserve(size_of::<Output>())
                    .map_err(|_| storage::marker())?;
                let mut row = cfg_directory::vector(bits.count_ones() as usize, payer)?;
                while bits != 0 {
                    charge(work)?;
                    row.push(LoanId(bits.trailing_zeros() as u16));
                    bits &= bits - 1;
                }
                compact_ids::from_vec_paid(row, payer)?
            };
            edges.push(LoanEdge {
                from: *from,
                to: *to,
                live: row,
            });
        }
        Ok((edges, ends))
    }

    struct Case {
        cfg: Cfg<'static>,
        live: Vec<Nodes>,
        expected: Rows,
        visits: usize,
    }

    fn fixture(points: u16, loans: usize, contains: fn(usize, u16) -> bool) -> Case {
        // Sorted fork/join edges, including crossings of dense word boundaries.
        let edges: Vec<_> = (0..points)
            .flat_map(|from| {
                [from + 1, from + 3]
                    .into_iter()
                    .filter(move |to| *to < points)
                    .map(move |to| (from, to))
            })
            .collect();
        let cfg = Cfg {
            adjacency: adjacency::Adjacency::build(points as usize, &edges).unwrap(),
            edges,
            nodes: cfg_directory::Nodes::Legacy(Default::default()),
            expressions: Vec::new(),
            points: Vec::new(),
        };
        let (live, refused, _) = with_limit_usage(usize::MAX, || {
            let payer = CfgReservation::acquire().unwrap();
            (0..loans)
                .map(|loan| {
                    let mut nodes = Nodes::new(points as usize, &payer).unwrap();
                    for node in (0..points).rev() {
                        if contains(loan, node) {
                            assert!(nodes.insert(node, &payer).unwrap());
                        }
                    }
                    nodes
                })
                .collect()
        });
        assert!(!refused);
        // Independent edge-major oracle reads only the fixture predicate.
        let mut expected = Vec::new();
        let mut ends = vec![Vec::new(); loans];
        let mut visits = 0;
        for (index, &(from, to)) in cfg.edges.iter().enumerate() {
            let mut row = Vec::new();
            for (loan, end) in ends.iter_mut().enumerate() {
                if contains(loan, from) {
                    visits += 1;
                    if contains(loan, to) {
                        row.push(LoanId(loan as u16));
                    } else {
                        end.push(index as u16);
                    }
                }
            }
            expected.push(LoanEdge {
                from,
                to,
                live: row.into_boxed_slice(),
            });
        }
        Case {
            cfg,
            live,
            expected: (expected, ends),
            visits,
        }
    }

    fn observe(
        case: &Case,
        candidate: bool,
        available: usize,
        floor: usize,
    ) -> (bool, usize, usize, Metrics) {
        let ((result, heap), refused, used, first) =
            with_limit_usage_refusal(available + floor, || {
                assert!(set_active_floor(floor));
                measure(|| {
                    let Ok(payer) = CfgReservation::acquire() else {
                        return (false, 0);
                    };
                    let mut work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
                    work.allocation = Some(&payer);
                    let result = publish(&case.cfg, &case.live, &mut work, candidate);
                    if let Ok(rows) = &result {
                        assert_eq!(rows, &case.expected);
                        assert_eq!(rows.0.capacity(), case.cfg.edges.len());
                        assert!(payer.first().is_none());
                    } else {
                        let reason = payer.first().expect("only physical refusal");
                        let allocated = current_metrics().allocated;
                        assert_eq!(payer.reserve(0), Err(reason));
                        assert!(publish(&case.cfg, &case.live, &mut work, candidate).is_err());
                        assert_eq!(payer.first(), Some(reason));
                        assert_eq!(current_metrics().allocated, allocated);
                    }
                    (result.is_ok(), work.used)
                })
            });
        let (ok, visits) = result;
        assert_eq!(ok, !refused);
        assert_eq!(ok, first.is_none());
        if let Some(first) = first {
            assert_eq!(first.floor, floor);
        }
        assert!(!heap.invalid && heap.live == 0);
        assert_eq!(heap.allocated, heap.freed);
        assert!(heap.allocated <= used && used <= available);
        (ok, used, visits, heap)
    }

    // All geometric growth requests and the final exact replacement, not
    // just the last capacity. Termination rows use the same pushes in both.
    fn prior_row(len: usize) -> usize {
        let mut capacity = 0;
        let mut slots = 0;
        while capacity < len {
            capacity = (capacity * 2).max(4);
            slots += capacity;
        }
        if capacity != len {
            slots += len;
        }
        size_of::<Vec<LoanId>>() + slots * size_of::<LoanId>()
    }

    fn compare(label: &str, case: Case) {
        let old = observe(&case, false, usize::MAX, 0);
        let new = observe(&case, true, usize::MAX, 0);
        assert!(old.0 && new.0);
        let rows = &case.expected.0;
        let nonempty = rows.iter().filter(|row| !row.live.is_empty()).count();
        let members: usize = rows.iter().map(|row| row.live.len()).sum();
        let packed = case.live.len() <= 32;
        let mut added = size_of::<Select>();
        let mut removed = 0usize;
        assert_eq!(old.2, case.visits);
        if packed {
            removed = rows.iter().map(|row| prior_row(row.live.len())).sum();
            let backing = rows.len() * size_of::<u32>() + members * size_of::<LoanId>();
            added += size_of::<Setup>()
                + rows.len() * size_of::<Edge>()
                + nonempty * (size_of::<Output>() + size_of::<Vec<LoanId>>())
                + members * size_of::<Member>()
                + backing;
            assert_eq!(new.2, case.visits + rows.len() + members);
            assert_eq!(old.3.allocated + backing, new.3.allocated + removed);
        } else {
            assert_eq!(new.2, case.visits);
            assert_eq!(new.3, old.3);
        }
        assert_eq!(old.1 + added, new.1 + removed);
        eprintln!(
            "OPT3337 {label} packed={packed} edges={} nonempty={nonempty} ids={members} \
             removed={removed} added={added} net={} old={} candidate={} work={}->{} heap={:?}->{:?}",
            rows.len(),
            old.1 as i128 - new.1 as i128,
            old.1,
            new.1,
            old.2,
            new.2,
            old.3,
            new.3,
        );
        for (candidate, exact, work_limit) in [(false, old.1, old.2), (true, new.1, new.2)] {
            for floor in [0, 7] {
                for available in [0, exact - 1, exact] {
                    let observation = observe(&case, candidate, available, floor);
                    assert_eq!(observation.0, available == exact);
                    if observation.0 {
                        assert_eq!((observation.1, observation.2), (exact, work_limit));
                    }
                }
            }
            // Work refusal has an ordinary semantic Diagnostic, so keep its
            // formatting outside the physical backing comparison.
            if work_limit != 0 {
                let ((), refused, _) = with_limit_usage(usize::MAX, || {
                    let payer = CfgReservation::acquire().unwrap();
                    let mut work = WorkCounter::new(work_limit - 1);
                    work.allocation = Some(&payer);
                    let failure = publish(&case.cfg, &case.live, &mut work, candidate).unwrap_err();
                    assert_eq!(
                        failure.message,
                        "loan analysis exceeds 1,000,000 checked work"
                    );
                    assert_eq!(work.used, work_limit);
                    let mut exact_work = WorkCounter::new(work_limit);
                    exact_work.allocation = Some(&payer);
                    let rows = publish(&case.cfg, &case.live, &mut exact_work, candidate).unwrap();
                    assert_eq!(rows, case.expected);
                    assert_eq!(exact_work.used, work_limit);
                    assert!(payer.first().is_none());
                });
                assert!(!refused);
            }
        }
    }

    #[test]
    fn paid_edge_masks_match_ordered_rows_work_and_drop() {
        compare("empty", fixture(0, 0, |_, _| false));
        compare("no-live", fixture(257, 3, |_, _| false));
        compare("single", fixture(71, 1, |_, node| node < 65));
        compare(
            "mixed",
            fixture(97, 7, |loan, node| (loan + node as usize) % 5 < 3),
        );
        compare("dense", fixture(71, 16, |_, _| true));
        for count in [32, 33] {
            // The final ID contributes to live and terminating rows on both
            // sides of the boundary. Truncation to a mask would lose ID 32.
            compare(
                if count == 32 { "bit31" } else { "fallback32" },
                fixture(69, count, |_, node| node < 67),
            );
        }
    }

    #[test]
    fn paid_edge_masks_reject_foreign_and_restored_payers() {
        for count in [1, 33] {
            let case = fixture(5, count, |_, _| true);
            let ((), refused, _, first) = with_limit_usage_refusal(usize::MAX, || {
                let payer = CfgReservation::acquire().unwrap();
                let mut work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
                work.allocation = Some(&payer);
                let mut reject = || {
                    let (result, observed) =
                        measure(|| publish(&case.cfg, &case.live, &mut work, true));
                    assert!(result.is_err());
                    assert_eq!(observed, Metrics::default());
                    assert_eq!(payer.first(), Some(Refused::Detached));
                    assert_eq!(work.used, 0);
                };
                let ((), child_refused, paid) = with_limit_usage(usize::MAX, &mut reject);
                assert!(!child_refused);
                assert_eq!(paid, 0);
                reject();
            });
            assert!(refused && first.is_some());
        }
    }
}
