//! Bounded binary search tree with logical cancellation points.
//!
//! The tree has `depth + 1` levels. The root seed is 1 and a node with seed
//! `s` has children `2s` and `2s + 1`. Every node owns two cancellation
//! points, ENTER before it starts and JOIN after its leaf ran or both children
//! completed and before `combine`. Points are numbered from 0 in depth-first
//! order: enter, left subtree, right subtree, join. A node of height `h`
//! spans `2 * (2^(h + 1) - 1)` points.
//!
//! The selected outcome is the one a serial walk would reach and does not
//! depend on worker count or completion order:
//!
//! - A point at or above `cutoff` is refused as `Stop::Cut(cutoff)`.
//! - A passed point that sees the external token is refused as
//!   `Stop::External(point)`.
//! - A leaf failure is `Stop::Failed` at its ENTER, a combine failure at its
//!   JOIN. A panicking callback is contained as `Failure::Panicked`.
//! - The stop with the lowest ordinal wins. Each point is visited at most
//!   once, so two stops never share an ordinal.
//!
//! A recorded stop lowers a shared limit. Points above the limit are refused
//! without running. Points below it still run, so a failure at a lower
//! ordinal is never hidden by a later cut, external observation or failure.
//! Every point below a returned `External(p)` therefore passed and its
//! callback succeeded, and a fresh token with `cutoff = p` returns `Cut(p)`.
//!
//! Nothing preempts a callback. A callback that is running when a stop is
//! recorded finishes, and its node stops at the next point. Each split lends
//! half its worker budget to the right subtree on a scoped thread joined
//! before the split returns. A refused launch runs that subtree on the
//! caller after the left one.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::{Cancellation, Failure};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Stop {
    /// The work cutoff refused this ordinal.
    Cut(usize),
    /// The external token was observed at this ordinal.
    External(usize),
    /// A leaf failed after this ENTER or a combine after this JOIN.
    Failed(usize, Failure),
}

impl Stop {
    fn ordinal(&self) -> usize {
        match self {
            Self::Cut(point) | Self::External(point) | Self::Failed(point, _) => *point,
        }
    }
}

/// Points spanned by a node of the given height.
fn span(height: usize) -> usize {
    2 * ((1 << (height + 1)) - 1)
}

/// Inputs are validated by the caller: `depth <= 7` and `workers >= 1`,
/// caller included. A `cutoff` at or above the tree's span never cuts.
pub(super) fn run(
    depth: usize,
    cutoff: usize,
    workers: usize,
    cancel: &Cancellation,
    leaf: impl Fn(i64) -> Result<i64, Failure> + Sync,
    combine: impl Fn(i64, i64) -> Result<i64, Failure> + Sync,
) -> Result<i64, Stop> {
    run_with(depth, cutoff, workers, cancel, leaf, combine, |_| true)
}

/// `admit` is consulted with the right child's seed before each thread
/// launch. Returning `false` is handled exactly like a launch refused by the
/// operating system.
fn run_with(
    depth: usize,
    cutoff: usize,
    workers: usize,
    cancel: &Cancellation,
    leaf: impl Fn(i64) -> Result<i64, Failure> + Sync,
    combine: impl Fn(i64, i64) -> Result<i64, Failure> + Sync,
    admit: impl Fn(i64) -> bool + Sync,
) -> Result<i64, Stop> {
    let shared = Shared {
        limit: AtomicUsize::new(cutoff),
        stop: Mutex::new(None),
        cancel,
        leaf: &leaf,
        combine: &combine,
        admit: &admit,
    };
    let value = shared.node(1, depth, 0, workers.max(1));
    let stop = shared
        .stop
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    match stop {
        Some(stop) => Err(stop),
        // Without a recorded stop only the cutoff can have refused a point.
        None => value.ok_or(Stop::Cut(cutoff)),
    }
}

struct Shared<'a, L, C, A> {
    /// Lowest refused ordinal so far. Starts at the cutoff and only falls.
    limit: AtomicUsize,
    stop: Mutex<Option<Stop>>,
    cancel: &'a Cancellation,
    leaf: &'a L,
    combine: &'a C,
    admit: &'a A,
}

impl<L, C, A> Shared<'_, L, C, A>
where
    L: Fn(i64) -> Result<i64, Failure> + Sync,
    C: Fn(i64, i64) -> Result<i64, Failure> + Sync,
    A: Fn(i64) -> bool + Sync,
{
    fn record(&self, stop: Stop) {
        let point = stop.ordinal();
        let mut held = self.stop.lock().unwrap_or_else(PoisonError::into_inner);
        let replace = match &*held {
            Some(current) => point < current.ordinal(),
            None => true,
        };
        if replace {
            *held = Some(stop);
        }
        self.limit.fetch_min(point, Ordering::SeqCst);
    }

    /// One cancellation point.
    fn pass(&self, point: usize) -> bool {
        if point >= self.limit.load(Ordering::SeqCst) {
            return false;
        }
        if self.cancel.is_cancelled() {
            self.record(Stop::External(point));
            return false;
        }
        true
    }

    fn call(&self, point: usize, run: impl FnOnce() -> Result<i64, Failure>) -> Option<i64> {
        let failure = match catch_unwind(AssertUnwindSafe(run)) {
            Ok(Ok(value)) => return Some(value),
            Ok(Err(failure)) => failure,
            Err(payload) => {
                drop(payload);
                Failure::Panicked
            }
        };
        self.record(Stop::Failed(point, failure));
        None
    }

    /// `None` means a stop at or below this subtree's last point is recorded
    /// or the cutoff refused one of its points.
    fn node(&self, seed: i64, height: usize, base: usize, workers: usize) -> Option<i64> {
        if !self.pass(base) {
            return None;
        }
        let join = base + span(height) - 1;
        if height == 0 {
            let value = self.call(base, || (self.leaf)(seed))?;
            return self.pass(join).then_some(value);
        }
        let below = height - 1;
        let (left_seed, right_seed) = (seed * 2, seed * 2 + 1);
        let (left_base, right_base) = (base + 1, base + 1 + span(below));
        let lent = workers / 2;
        let (left, right) = if lent > 0 && (self.admit)(right_seed) {
            std::thread::scope(|scope| {
                let spawned = std::thread::Builder::new()
                    .name(format!("spx-search-{right_seed}"))
                    .spawn_scoped(scope, move || {
                        self.node(right_seed, below, right_base, lent)
                    });
                let left = self.node(left_seed, below, left_base, workers - lent);
                let right = match spawned {
                    Ok(handle) => handle.join().unwrap_or_else(|payload| {
                        drop(payload);
                        self.record(Stop::Failed(right_base, Failure::Panicked));
                        None
                    }),
                    Err(_) => self.node(right_seed, below, right_base, 1),
                };
                (left, right)
            })
        } else {
            // A stopped left subtree leaves every right point above the limit.
            let left = self.node(left_seed, below, left_base, workers)?;
            (Some(left), self.node(right_seed, below, right_base, 1))
        };
        let (left, right) = (left?, right?);
        if !self.pass(join) {
            return None;
        }
        self.call(join, || (self.combine)(left, right))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::AtomicBool;
    use std::sync::Condvar;
    use std::time::{Duration, Instant};

    /// Upper bound on any wait. A missing peer fails the test, never hangs it.
    const PATIENCE: Duration = Duration::from_secs(20);

    struct Gate {
        arrived: Mutex<usize>,
        changed: Condvar,
    }

    impl Gate {
        fn new() -> Self {
            Self {
                arrived: Mutex::new(0),
                changed: Condvar::new(),
            }
        }

        fn arrive(&self) {
            *self.arrived.lock().unwrap() += 1;
            self.changed.notify_all();
        }

        fn wait_for(&self, parties: usize) -> bool {
            let deadline = Instant::now() + PATIENCE;
            let mut arrived = self.arrived.lock().unwrap();
            while *arrived < parties {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                arrived = self.changed.wait_timeout(arrived, left).unwrap().0;
            }
            true
        }
    }

    #[derive(Default)]
    struct Log {
        leaves: Mutex<Vec<i64>>,
        combines: AtomicUsize,
    }

    impl Log {
        fn leaf(&self, seed: i64) -> Result<i64, Failure> {
            self.leaves.lock().unwrap().push(seed);
            Ok(leaf_value(seed))
        }

        fn combine(&self, left: i64, right: i64) -> Result<i64, Failure> {
            self.combines.fetch_add(1, Ordering::SeqCst);
            Ok(mix(left, right))
        }

        fn seeds(&self) -> Vec<i64> {
            let mut seeds = self.leaves.lock().unwrap().clone();
            seeds.sort_unstable();
            seeds
        }

        fn combines(&self) -> usize {
            self.combines.load(Ordering::SeqCst)
        }
    }

    fn leaf_value(seed: i64) -> i64 {
        seed * 3 + 1
    }

    /// Not commutative, so a swapped pair changes the result.
    fn mix(left: i64, right: i64) -> i64 {
        left * 31 + right
    }

    fn reference(seed: i64, height: usize) -> i64 {
        if height == 0 {
            return leaf_value(seed);
        }
        mix(
            reference(seed * 2, height - 1),
            reference(seed * 2 + 1, height - 1),
        )
    }

    /// Leaf `(ENTER, seed)` pairs and inner JOIN ordinals, derived
    /// independently of the engine's walk.
    fn plan(
        seed: i64,
        height: usize,
        base: usize,
        leaves: &mut Vec<(usize, i64)>,
        joins: &mut Vec<usize>,
    ) {
        if height == 0 {
            leaves.push((base, seed));
            return;
        }
        let below = height - 1;
        plan(seed * 2, below, base + 1, leaves, joins);
        plan(seed * 2 + 1, below, base + 1 + span(below), leaves, joins);
        joins.push(base + span(height) - 1);
    }

    fn planned(depth: usize) -> (Vec<(usize, i64)>, Vec<usize>) {
        let (mut leaves, mut joins) = (Vec::new(), Vec::new());
        plan(1, depth, 0, &mut leaves, &mut joins);
        (leaves, joins)
    }

    #[test]
    fn points_follow_the_documented_layout() {
        assert_eq!(span(0), 2);
        assert_eq!(span(7), 510);
        let (leaves, joins) = planned(2);
        assert_eq!(leaves, [(2, 4), (4, 5), (8, 6), (10, 7)]);
        assert_eq!(joins, [6, 12, 13]);
    }

    #[test]
    fn every_cutoff_selects_the_serial_outcome_for_every_worker_count() {
        for depth in 0..=3 {
            let total = span(depth);
            let (leaves, joins) = planned(depth);
            for workers in 1..=4 {
                for cutoff in 0..=total + 1 {
                    let log = Log::default();
                    let result = run(
                        depth,
                        cutoff,
                        workers,
                        &Cancellation::new(),
                        |seed| log.leaf(seed),
                        |left, right| log.combine(left, right),
                    );
                    let expected = if cutoff < total {
                        Err(Stop::Cut(cutoff))
                    } else {
                        Ok(reference(1, depth))
                    };
                    assert_eq!(result, expected, "{depth} {workers} {cutoff}");
                    // No callback runs at or after the cutoff on any worker.
                    let seeds: Vec<i64> = leaves
                        .iter()
                        .filter(|(enter, _)| *enter < cutoff)
                        .map(|(_, seed)| *seed)
                        .collect();
                    assert_eq!(log.seeds(), seeds, "{depth} {workers} {cutoff}");
                    let combined = joins.iter().filter(|join| **join < cutoff).count();
                    assert_eq!(log.combines(), combined, "{depth} {workers} {cutoff}");
                }
            }
        }
    }

    #[test]
    fn a_leaf_failure_is_selected_at_its_enter_and_lower_work_drains() {
        let (leaves, _) = planned(3);
        for &(enter, bad) in &leaves {
            for workers in 1..=4 {
                let log = Log::default();
                let result = run(
                    3,
                    usize::MAX,
                    workers,
                    &Cancellation::new(),
                    |seed| {
                        let value = log.leaf(seed)?;
                        if seed >= bad {
                            // Later leaves fail too and must not be selected.
                            return Err(if seed == bad {
                                Failure::Steps
                            } else {
                                Failure::Depth
                            });
                        }
                        Ok(value)
                    },
                    |left, right| log.combine(left, right),
                );
                assert_eq!(result, Err(Stop::Failed(enter, Failure::Steps)));
                let seeds = log.seeds();
                assert!(leaves
                    .iter()
                    .filter(|(point, _)| *point <= enter)
                    .all(|(_, seed)| seeds.contains(seed)));
                if workers == 1 {
                    assert_eq!(seeds.last(), Some(&bad));
                }
            }
        }
    }

    #[test]
    fn simultaneous_failures_select_the_lowest_point() {
        for workers in [1, 2, 4] {
            let gate = Gate::new();
            let met = AtomicBool::new(true);
            let result = run(
                2,
                usize::MAX,
                workers,
                &Cancellation::new(),
                |seed| {
                    gate.arrive();
                    // Every worker holds a leaf before any of them fails.
                    if !gate.wait_for(workers) {
                        met.store(false, Ordering::SeqCst);
                    }
                    Err(match seed {
                        4 => Failure::Steps,
                        5 => Failure::Depth,
                        6 => Failure::Rejected,
                        _ => Failure::TooLarge,
                    })
                },
                |left, right| Ok(mix(left, right)),
            );
            assert!(met.load(Ordering::SeqCst), "{workers}");
            assert_eq!(result, Err(Stop::Failed(2, Failure::Steps)), "{workers}");
        }
    }

    #[test]
    fn a_delayed_left_sibling_still_completes_under_a_right_failure() {
        let gate = Gate::new();
        let met = AtomicBool::new(true);
        let log = Log::default();
        let result = run(
            2,
            usize::MAX,
            2,
            &Cancellation::new(),
            |seed| {
                let value = log.leaf(seed)?;
                match seed {
                    4 => {
                        if !gate.wait_for(1) {
                            met.store(false, Ordering::SeqCst);
                        }
                        Ok(value)
                    }
                    6 => {
                        gate.arrive();
                        Err(Failure::Rejected)
                    }
                    _ => Ok(value),
                }
            },
            |left, right| log.combine(left, right),
        );
        assert!(met.load(Ordering::SeqCst));
        assert_eq!(result, Err(Stop::Failed(8, Failure::Rejected)));
        // The left subtree drains and combines. Nothing after the failure runs.
        assert_eq!(log.seeds(), [4, 5, 6]);
        assert_eq!(log.combines(), 1);
    }

    #[test]
    fn a_combine_failure_is_selected_at_its_join_and_survives_cancellation() {
        for workers in 1..=4 {
            let token = Cancellation::new();
            let result = run(
                1,
                usize::MAX,
                workers,
                &token,
                |seed| Ok(leaf_value(seed)),
                |_, _| {
                    token.cancel();
                    Err(Failure::Depth)
                },
            );
            assert_eq!(result, Err(Stop::Failed(5, Failure::Depth)), "{workers}");
        }
    }

    #[test]
    fn cancellation_before_dispatch_runs_nothing() {
        for workers in 1..=4 {
            let token = Cancellation::new();
            token.cancel();
            let log = Log::default();
            let result = run(
                3,
                usize::MAX,
                workers,
                &token,
                |seed| log.leaf(seed),
                |left, right| log.combine(left, right),
            );
            assert_eq!(result, Err(Stop::External(0)));
            assert!(log.seeds().is_empty());
            assert_eq!(log.combines(), 0);
        }
    }

    #[test]
    fn one_worker_observes_cancellation_at_the_next_point_and_replays_as_a_cut() {
        let token = Cancellation::new();
        let log = Log::default();
        let result = run(
            2,
            usize::MAX,
            1,
            &token,
            |seed| {
                if seed == 5 {
                    token.cancel();
                }
                log.leaf(seed)
            },
            |left, right| log.combine(left, right),
        );
        // No preemption: leaf 5 finishes, then its JOIN observes the token.
        assert_eq!(result, Err(Stop::External(5)));
        let replay = Log::default();
        let replayed = run(
            2,
            5,
            1,
            &Cancellation::new(),
            |seed| replay.leaf(seed),
            |left, right| replay.combine(left, right),
        );
        assert_eq!(replayed, Err(Stop::Cut(5)));
        assert_eq!(log.seeds(), replay.seeds());
        assert_eq!(log.combines(), replay.combines());
    }

    /// Leaf 6 cancels on the lent worker while leaf 4 is held on the caller.
    fn cancelled_from_a_sibling(left: Result<i64, Failure>) -> (Result<i64, Stop>, Vec<i64>) {
        let token = Cancellation::new();
        let (held, fired) = (Gate::new(), Gate::new());
        let met = AtomicBool::new(true);
        let log = Log::default();
        let result = run(
            2,
            usize::MAX,
            2,
            &token,
            |seed| {
                let value = log.leaf(seed)?;
                match seed {
                    4 => {
                        held.arrive();
                        if !fired.wait_for(1) {
                            met.store(false, Ordering::SeqCst);
                        }
                        left.clone()
                    }
                    6 => {
                        if !held.wait_for(1) {
                            met.store(false, Ordering::SeqCst);
                        }
                        token.cancel();
                        fired.arrive();
                        Ok(value)
                    }
                    _ => Ok(value),
                }
            },
            |left, right| log.combine(left, right),
        );
        assert!(met.load(Ordering::SeqCst));
        (result, log.seeds())
    }

    #[test]
    fn the_lowest_external_observation_is_selected_and_replays_as_a_cut() {
        let (result, seeds) = cancelled_from_a_sibling(Ok(leaf_value(4)));
        assert_eq!(result, Err(Stop::External(3)));
        assert_eq!(seeds, [4, 6]);
        let replayed = run(
            2,
            3,
            2,
            &Cancellation::new(),
            |seed| Ok(leaf_value(seed)),
            |left, right| Ok(mix(left, right)),
        );
        assert_eq!(replayed, Err(Stop::Cut(3)));
    }

    #[test]
    fn an_external_observation_does_not_hide_an_earlier_failure() {
        let (result, _) = cancelled_from_a_sibling(Err(Failure::Steps));
        assert_eq!(result, Err(Stop::Failed(2, Failure::Steps)));
    }

    #[test]
    fn a_failure_survives_cancellation_raised_in_the_same_callback() {
        let token = Cancellation::new();
        let result = run(
            1,
            usize::MAX,
            1,
            &token,
            |_| {
                token.cancel();
                Err(Failure::Steps)
            },
            |left, right| Ok(mix(left, right)),
        );
        assert_eq!(result, Err(Stop::Failed(1, Failure::Steps)));
    }

    #[test]
    fn a_panicking_callback_is_contained_at_its_point() {
        for workers in 1..=4 {
            let result = run(
                2,
                usize::MAX,
                workers,
                &Cancellation::new(),
                |seed| {
                    assert_ne!(seed, 5, "contained test panic");
                    Ok(leaf_value(seed))
                },
                |left, right| Ok(mix(left, right)),
            );
            assert_eq!(result, Err(Stop::Failed(4, Failure::Panicked)), "{workers}");
        }
    }

    #[test]
    fn refused_launches_fall_back_to_the_caller() {
        let threads = Mutex::new(HashSet::new());
        let result = run_with(
            3,
            usize::MAX,
            4,
            &Cancellation::new(),
            |seed| {
                threads.lock().unwrap().insert(std::thread::current().id());
                Ok(leaf_value(seed))
            },
            |left, right| Ok(mix(left, right)),
            |_| false,
        );
        assert_eq!(result, Ok(reference(1, 3)));
        let threads = threads.into_inner().unwrap();
        assert_eq!(threads.len(), 1);
        assert!(threads.contains(&std::thread::current().id()));

        // Refusing only the root split still lets the left subtree lend.
        let partial = run_with(
            3,
            usize::MAX,
            4,
            &Cancellation::new(),
            |seed| Ok(leaf_value(seed)),
            |left, right| Ok(mix(left, right)),
            |seed| seed != 3,
        );
        assert_eq!(partial, Ok(reference(1, 3)));
    }

    #[test]
    fn four_workers_hold_four_leaves_at_once() {
        let gate = Gate::new();
        let met = AtomicBool::new(true);
        let result = run(
            2,
            usize::MAX,
            4,
            &Cancellation::new(),
            |seed| {
                gate.arrive();
                if !gate.wait_for(4) {
                    met.store(false, Ordering::SeqCst);
                }
                Ok(leaf_value(seed))
            },
            |left, right| Ok(mix(left, right)),
        );
        assert!(met.load(Ordering::SeqCst));
        assert_eq!(result, Ok(reference(1, 2)));
    }
}
