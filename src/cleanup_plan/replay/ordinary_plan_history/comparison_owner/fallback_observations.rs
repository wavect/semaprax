//! Distinguish work replay from physical comparisons on complete pairs only.
use super::super::*;

#[test]
fn shared_prefix_fallback_counts_certified_and_compared_items_without_tail_rounds() {
    let program = super::super::super::super::super::tests::program();
    let function = &program.functions[0];
    let width = 16;
    for shared in [true, false] {
        // The same four paths as the scoped capture. Every common segment
        // has equal contents, but only one arm shares the actual arena index.
        let observe = |old| {
            run_traced(
                function,
                width,
                1,
                shared,
                0,
                old,
                MAX_REPLAY_WORK_UNITS,
                64 * 1024 * 1024,
                0,
                false,
                true,
            )
        };
        let old = observe(true);
        let current = observe(false);
        let row = &current.row;
        assert!(old.row.complete && row.complete);
        assert!(current.observed.0 .0.result.is_ok());
        assert_eq!(old.observed.0 .0, current.observed.0 .0);
        assert_eq!(old.observed.0 .1, current.observed.0 .1);
        assert_eq!(swaps(&old), swaps(&current));
        assert_eq!((row.pairs, row.rounds), (7, 119));
        assert_eq!((old.row.pairs, old.row.rounds), (row.pairs, row.rounds));
        let (old_extra, new_extra) = reachable_delta(4);
        assert_eq!(
            current.observed.2 + removed(row) + old_extra,
            old.observed.2 + added(row) + new_extra
        );

        // One nonempty segment per path. A foreign right view consumes its
        // first head by value comparison. The remaining 15 equal items take
        // the loaded independent loop, one content comparison per turn.
        // A same-ID first head instead uses the certificate, then replays
        // five individual work charges for each subsequent observation.
        assert_eq!(row.identity_detectors, row.pairs);
        assert_eq!(row.identity_hits, row.certified_firsts);
        assert_eq!(row.certified_firsts + row.certified_views, row.pairs);
        assert_eq!(row.independent_runs, row.certified_views);
        assert_eq!(row.independent_turns, row.independent_runs * (width - 1));
        assert_eq!(row.identity_observations, row.identity_hits * (width - 1));
        assert_eq!(row.identity_work, row.identity_observations * 5);
        let fallback = row.certified_views + row.independent_turns;
        let certified = row.certified_firsts + row.identity_observations;
        assert_eq!(
            (certified, fallback),
            if shared { (112, 0) } else { (0, 112) }
        );

        // Each pair ends in a different tail or exhaustion. Keep that
        // deciding round out of both common-segment counts.
        assert_eq!(row.rounds, certified + fallback + row.pairs);
        assert_eq!(row.shared_boundary_complete, 0);
        assert_eq!(row.identity_bodies, 0);
        assert_eq!(row.identity_probes, row.identity_hits);
        // The immediate old comparator used two ordinary STEP packets per
        // replayed item. Independent turns still read both heads even though
        // they replace both ordinary packets with one funded loop body.
        assert_eq!(
            old.row.value_steps,
            row.value_steps
                + row.certified_bases
                + 2 * row.identity_observations
                + 2 * row.independent_turns
                + 4 * row.shared_boundary_complete
                + 2 * row.fused_turns
        );
        eprintln!(
            "OPT899 shared={shared} pairs={} rounds={} hits={} certified_first={} replayed={} replay_work={} fallback_first={} fallback_loaded={} tail_or_exhaustion={} old/current_STEP={}/{} old/current_bytes={}/{} added={} removed={}",
            row.pairs, row.rounds, row.identity_hits, row.certified_firsts,
            row.identity_observations, row.identity_work, row.certified_views,
            row.independent_turns, row.pairs, old.row.value_steps, row.value_steps,
            old.observed.2, current.observed.2, added(row), removed(row)
        );
    }
}
