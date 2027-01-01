//! Ordered bounded map over a prevalidated input vector.
//!
//! Workers, the caller included, claim contiguous chunks in ascending index
//! order. Each worker holds at most one claimed chunk and one chunk of
//! results, so temporary storage is `workers * chunk` items beyond the input
//! and the output slots. Every worker is a scoped thread joined before
//! `ordered` returns. A refused thread launch leaves the remaining work to
//! the caller.
//!
//! The selected outcome does not depend on completion order:
//!
//! - Cancellation is observed before each item and once before publication.
//!   An observed cancellation selects `Error::Cancelled` over any failure
//!   and over a complete result.
//! - Otherwise the failure with the lowest input index is selected. Chunks
//!   are claimed in ascending order, so every index below a recorded failure
//!   is already claimed and still runs. Items above it are dropped unmapped.
//! - Otherwise every item was mapped exactly once and the values are
//!   published in input order.
//!
//! A panicking callback is contained as `Failure::Panicked` at its index.
//! Every input is consumed or dropped before `ordered` returns.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Cancellation, Config, Error, Failure};

const NO_FAILURE: usize = usize::MAX;

pub(super) fn ordered<T: Send, F: Fn(T) -> Result<i64, Failure> + Sync>(
    config: Config,
    inputs: Vec<T>,
    cancel: &Cancellation,
    map: F,
) -> Result<Vec<i64>, Error> {
    run(config, inputs, cancel, map, |_| true)
}

/// `admit` is consulted before each thread launch. Returning `false` is
/// handled exactly like a launch refused by the operating system.
fn run<T, F, L>(
    config: Config,
    inputs: Vec<T>,
    cancel: &Cancellation,
    map: F,
    mut admit: L,
) -> Result<Vec<i64>, Error>
where
    T: Send,
    F: Fn(T) -> Result<i64, Failure> + Sync,
    L: FnMut(usize) -> bool,
{
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let len = inputs.len();
    if len == 0 {
        return Ok(Vec::new());
    }
    let chunk = config.chunk.max(1);
    let workers = config.workers.min(len.div_ceil(chunk)).max(1);
    let shared = Shared {
        state: Mutex::new(State {
            pending: inputs.into_iter(),
            next: 0,
            slots: vec![None; len],
            failure: None,
        }),
        lowest: AtomicUsize::new(NO_FAILURE),
        cancelled: AtomicBool::new(false),
        cancel,
        map: &map,
        chunk,
    };
    std::thread::scope(|scope| {
        for worker in 1..workers {
            let launched = admit(worker)
                && std::thread::Builder::new()
                    .name(format!("spx-collection-{worker}"))
                    .spawn_scoped(scope, || shared.work())
                    .is_ok();
            if !launched {
                break;
            }
        }
        shared.work();
    });
    let observed = shared.cancelled.load(Ordering::SeqCst);
    let State {
        pending,
        slots,
        failure,
        ..
    } = shared
        .state
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    drop(pending);
    if observed || cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if let Some((index, failure)) = failure {
        return Err(Error::Failed { index, failure });
    }
    // Every slot is filled here. A missing one fails closed, never as zero.
    slots
        .into_iter()
        .enumerate()
        .map(|(index, slot)| {
            slot.ok_or(Error::Failed {
                index,
                failure: Failure::Rejected,
            })
        })
        .collect()
}

struct State<T> {
    pending: std::vec::IntoIter<T>,
    next: usize,
    slots: Vec<Option<i64>>,
    failure: Option<(usize, Failure)>,
}

struct Shared<'a, T, F> {
    state: Mutex<State<T>>,
    lowest: AtomicUsize,
    cancelled: AtomicBool,
    cancel: &'a Cancellation,
    map: &'a F,
    chunk: usize,
}

impl<T, F: Fn(T) -> Result<i64, Failure>> Shared<'_, T, F> {
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn observe_cancel(&self) -> bool {
        if self.cancelled.load(Ordering::SeqCst) {
            return true;
        }
        if self.cancel.is_cancelled() {
            self.cancelled.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    fn claim(&self) -> Option<(usize, Vec<T>)> {
        if self.observe_cancel() {
            return None;
        }
        let mut state = self.lock();
        if state.failure.is_some() {
            return None;
        }
        let start = state.next;
        let items: Vec<T> = state.pending.by_ref().take(self.chunk).collect();
        if items.is_empty() {
            return None;
        }
        state.next = start + items.len();
        Some((start, items))
    }

    fn fail(&self, index: usize, failure: Failure) {
        let mut state = self.lock();
        let replace = match &state.failure {
            Some((held, _)) => index < *held,
            None => true,
        };
        if replace {
            state.failure = Some((index, failure));
        }
        self.lowest.fetch_min(index, Ordering::SeqCst);
    }

    fn publish(&self, start: usize, results: &mut Vec<i64>) {
        let mut state = self.lock();
        for (offset, value) in results.drain(..).enumerate() {
            if let Some(slot) = state.slots.get_mut(start + offset) {
                *slot = Some(value);
            }
        }
    }

    fn work(&self) {
        let mut results = Vec::with_capacity(self.chunk);
        while let Some((start, items)) = self.claim() {
            results.clear();
            let mut complete = true;
            // Leaving the loop early drops the chunk's unmapped items here.
            for (offset, item) in items.into_iter().enumerate() {
                let index = start + offset;
                if self.observe_cancel() || index > self.lowest.load(Ordering::SeqCst) {
                    complete = false;
                    break;
                }
                let map = self.map;
                let failure = match catch_unwind(AssertUnwindSafe(move || map(item))) {
                    Ok(Ok(value)) => {
                        results.push(value);
                        continue;
                    }
                    Ok(Err(failure)) => failure,
                    Err(payload) => {
                        drop(payload);
                        Failure::Panicked
                    }
                };
                self.fail(index, failure);
                complete = false;
                break;
            }
            if complete {
                self.publish(start, &mut results);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::{Arc, Condvar};
    use std::thread::ThreadId;
    use std::time::{Duration, Instant};

    /// Upper bound on any wait. A missing peer fails the test, never hangs it.
    const PATIENCE: Duration = Duration::from_secs(20);

    fn config(workers: usize, chunk: usize) -> Config {
        Config {
            workers,
            chunk,
            max_steps: 1,
        }
    }

    fn values(result: Result<Vec<i64>, Error>) -> Vec<i64> {
        match result {
            Ok(values) => values,
            Err(Error::Cancelled) => panic!("expected values, got cancellation"),
            Err(Error::Failed { index, failure }) => {
                panic!("expected values, got {failure:?} at {index}")
            }
            Err(_) => panic!("expected values, got another error"),
        }
    }

    fn failed(result: Result<Vec<i64>, Error>) -> (usize, Failure) {
        match result {
            Err(Error::Failed { index, failure }) => (index, failure),
            Ok(values) => panic!("expected a failure, got {values:?}"),
            Err(_) => panic!("expected a failure, got another error"),
        }
    }

    fn is_cancelled(result: &Result<Vec<i64>, Error>) -> bool {
        matches!(result, Err(Error::Cancelled))
    }

    fn signed(index: usize) -> i64 {
        i64::try_from(index).expect("test index fits i64")
    }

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

    struct Tracked {
        index: usize,
        drops: Arc<AtomicUsize>,
    }

    impl Drop for Tracked {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Census {
        drops: Arc<AtomicUsize>,
        calls: Vec<AtomicUsize>,
    }

    impl Census {
        fn new(len: usize) -> (Self, Vec<Tracked>) {
            let drops = Arc::new(AtomicUsize::new(0));
            let inputs = (0..len)
                .map(|index| Tracked {
                    index,
                    drops: Arc::clone(&drops),
                })
                .collect();
            let calls = (0..len).map(|_| AtomicUsize::new(0)).collect();
            (Self { drops, calls }, inputs)
        }

        fn enter(&self, item: &Tracked) -> usize {
            self.calls[item.index].fetch_add(1, Ordering::SeqCst);
            item.index
        }

        fn calls(&self) -> Vec<usize> {
            self.calls
                .iter()
                .map(|count| count.load(Ordering::SeqCst))
                .collect()
        }

        fn drops(&self) -> usize {
            self.drops.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn empty_and_singleton_inputs_publish_without_extra_work() {
        let cancel = Cancellation::new();
        let calls = AtomicUsize::new(0);
        let map = |value: i64| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(value + 1)
        };
        assert_eq!(
            values(ordered(config(4, 8), Vec::new(), &cancel, map)),
            Vec::<i64>::new()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(values(ordered(config(4, 8), vec![41], &cancel, map)), [42]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn output_order_is_independent_of_workers_and_chunks() {
        let cancel = Cancellation::new();
        for len in [0_usize, 1, 2, 7, 64, 65, 256] {
            let inputs: Vec<i64> = (0..len).map(signed).collect();
            let expected: Vec<i64> = inputs.iter().map(|value| value * 3 - 7).collect();
            for workers in 1..=4 {
                for chunk in [1, 2, 3, 5, 64] {
                    let actual = values(ordered(
                        config(workers, chunk),
                        inputs.clone(),
                        &cancel,
                        |value| Ok(value * 3 - 7),
                    ));
                    assert_eq!(
                        actual, expected,
                        "len {len} workers {workers} chunk {chunk}"
                    );
                }
            }
        }
    }

    #[test]
    fn success_maps_and_disposes_each_owned_input_exactly_once() {
        let cancel = Cancellation::new();
        for workers in 1..=4 {
            let (census, inputs) = Census::new(10);
            let actual = values(ordered(config(workers, 3), inputs, &cancel, |item| {
                Ok(signed(census.enter(&item)) * 2)
            }));
            assert_eq!(actual, (0..10).map(|index| index * 2).collect::<Vec<i64>>());
            assert_eq!(census.calls(), [1; 10]);
            assert_eq!(census.drops(), 10);
        }
    }

    #[test]
    fn rendezvous_proves_callbacks_overlap() {
        let cancel = Cancellation::new();
        for workers in [2_usize, 4] {
            let gate = Gate::new();
            let threads = Mutex::new(HashSet::<ThreadId>::new());
            let inputs: Vec<i64> = (0..workers).map(signed).collect();
            let actual = values(ordered(
                config(workers, 1),
                inputs.clone(),
                &cancel,
                |value| {
                    threads.lock().unwrap().insert(std::thread::current().id());
                    gate.arrive();
                    // No callback returns until every callback is in flight.
                    if gate.wait_for(workers) {
                        Ok(value)
                    } else {
                        Err(Failure::Rejected)
                    }
                },
            ));
            assert_eq!(actual, inputs);
            assert_eq!(threads.lock().unwrap().len(), workers);
        }
    }

    #[test]
    fn in_flight_callbacks_never_exceed_the_worker_bound() {
        let cancel = Cancellation::new();
        let in_flight = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let threads = Mutex::new(HashSet::<ThreadId>::new());
        let inputs: Vec<i64> = (0..256).collect();
        let actual = values(ordered(config(3, 1), inputs.clone(), &cancel, |value| {
            threads.lock().unwrap().insert(std::thread::current().id());
            peak.fetch_max(
                in_flight.fetch_add(1, Ordering::SeqCst) + 1,
                Ordering::SeqCst,
            );
            std::thread::yield_now();
            in_flight.fetch_sub(1, Ordering::SeqCst);
            Ok(value)
        }));
        assert_eq!(actual, inputs);
        assert!(peak.load(Ordering::SeqCst) <= 3);
        assert!(threads.lock().unwrap().len() <= 3);
    }

    #[test]
    fn lowest_index_failure_wins_when_a_later_failure_completes_first() {
        let cancel = Cancellation::new();
        let (census, inputs) = Census::new(8);
        let later_failed = Gate::new();
        let later_was_first = AtomicBool::new(false);
        let result = ordered(config(2, 1), inputs, &cancel, |item| {
            match census.enter(&item) {
                2 => {
                    later_was_first.store(later_failed.wait_for(1), Ordering::SeqCst);
                    Err(Failure::Steps)
                }
                5 => {
                    later_failed.arrive();
                    Err(Failure::Depth)
                }
                index => Ok(signed(index)),
            }
        });
        assert_eq!(failed(result), (2, Failure::Steps));
        assert!(later_was_first.load(Ordering::SeqCst));
        // The only other worker stopped at index 5, so 6 and 7 never ran.
        assert_eq!(census.calls(), [1, 1, 1, 1, 1, 1, 0, 0]);
        assert_eq!(census.drops(), 8);
    }

    #[test]
    fn lowest_index_failure_wins_when_it_completes_first() {
        let cancel = Cancellation::new();
        for workers in 1..=4 {
            let (census, inputs) = Census::new(12);
            let result = ordered(config(workers, 2), inputs, &cancel, |item| {
                match census.enter(&item) {
                    3 => Err(Failure::TooLarge),
                    9 => Err(Failure::Rejected),
                    index => Ok(signed(index)),
                }
            });
            assert_eq!(failed(result), (3, Failure::TooLarge));
            assert!(census.calls().iter().all(|count| *count <= 1));
            assert_eq!(census.calls()[..4], [1; 4]);
            assert_eq!(census.drops(), 12);
        }
    }

    #[test]
    fn serial_failure_stops_unneeded_work_and_disposes_the_rest() {
        let cancel = Cancellation::new();
        let (census, inputs) = Census::new(8);
        let result = ordered(config(1, 4), inputs, &cancel, |item| {
            match census.enter(&item) {
                2 => Err(Failure::Depth),
                5 => Err(Failure::Steps),
                index => Ok(signed(index)),
            }
        });
        assert_eq!(failed(result), (2, Failure::Depth));
        assert_eq!(census.calls(), [1, 1, 1, 0, 0, 0, 0, 0]);
        assert_eq!(census.drops(), 8);
    }

    #[test]
    fn a_panicking_callback_is_contained_at_its_index() {
        let cancel = Cancellation::new();
        for workers in [1, 2] {
            let (census, inputs) = Census::new(6);
            let result = ordered(config(workers, 2), inputs, &cancel, |item| {
                let index = census.enter(&item);
                assert!(index != 3, "deliberate test panic");
                Ok(signed(index))
            });
            assert_eq!(failed(result), (3, Failure::Panicked));
            assert_eq!(census.drops(), 6);
        }
    }

    #[test]
    fn prior_cancellation_runs_nothing() {
        let cancel = Cancellation::new();
        cancel.cancel();
        let (census, inputs) = Census::new(5);
        let result = ordered(config(4, 1), inputs, &cancel, |item| {
            Ok(signed(census.enter(&item)))
        });
        assert!(is_cancelled(&result));
        assert_eq!(census.calls(), [0; 5]);
        assert_eq!(census.drops(), 5);
        assert!(is_cancelled(&ordered(
            config(1, 1),
            Vec::<i64>::new(),
            &cancel,
            Ok
        )));
    }

    #[test]
    fn serial_cancellation_stops_before_the_next_item() {
        let cancel = Cancellation::new();
        let (census, inputs) = Census::new(8);
        let result = ordered(config(1, 2), inputs, &cancel, |item| {
            let index = census.enter(&item);
            if index == 3 {
                cancel.cancel();
            }
            Ok(signed(index))
        });
        assert!(is_cancelled(&result));
        assert_eq!(census.calls(), [1, 1, 1, 1, 0, 0, 0, 0]);
        assert_eq!(census.drops(), 8);
    }

    #[test]
    fn cancellation_wins_over_a_failure_and_over_a_complete_result() {
        let cancel = Cancellation::new();
        let result = ordered(config(1, 1), vec![0_i64, 1], &cancel, |value| {
            if value == 1 {
                cancel.cancel();
                return Err(Failure::Steps);
            }
            Ok(value)
        });
        assert!(is_cancelled(&result));

        let cancel = Cancellation::new();
        let result = ordered(config(2, 2), vec![0_i64, 1, 2], &cancel, |value| {
            if value == 2 {
                cancel.cancel();
            }
            Ok(value)
        });
        assert!(is_cancelled(&result));
    }

    #[test]
    fn cancellation_during_overlapping_work_publishes_nothing() {
        let cancel = Cancellation::new();
        let (census, inputs) = Census::new(6);
        let gate = Gate::new();
        let met = AtomicBool::new(false);
        let result = ordered(config(2, 1), inputs, &cancel, |item| {
            let index = census.enter(&item);
            if index == 1 {
                cancel.cancel();
            }
            if index <= 1 {
                gate.arrive();
                // Index 0 stays in flight until index 1 has cancelled.
                if gate.wait_for(2) {
                    met.store(true, Ordering::SeqCst);
                }
            }
            Ok(signed(index))
        });
        assert!(is_cancelled(&result));
        assert!(met.load(Ordering::SeqCst));
        assert_eq!(census.calls(), [1, 1, 0, 0, 0, 0]);
        assert_eq!(census.drops(), 6);
    }

    #[test]
    fn refused_thread_launch_falls_back_to_the_caller() {
        let cancel = Cancellation::new();
        let caller = std::thread::current().id();
        let threads = Mutex::new(HashSet::<ThreadId>::new());
        let mut asked = Vec::new();
        let inputs: Vec<i64> = (0..23).collect();
        let actual = values(run(
            config(4, 3),
            inputs.clone(),
            &cancel,
            |value| {
                threads.lock().unwrap().insert(std::thread::current().id());
                Ok(value)
            },
            |worker| {
                asked.push(worker);
                false
            },
        ));
        assert_eq!(actual, inputs);
        assert_eq!(asked, [1]);
        assert_eq!(*threads.lock().unwrap(), HashSet::from([caller]));
    }

    #[test]
    fn partial_thread_launch_keeps_order_failure_selection_and_disposal() {
        let cancel = Cancellation::new();
        let mut asked = Vec::new();
        let (census, inputs) = Census::new(9);
        let result = run(
            config(4, 2),
            inputs,
            &cancel,
            |item| match census.enter(&item) {
                4 => Err(Failure::Steps),
                index => Ok(signed(index)),
            },
            |worker| {
                asked.push(worker);
                worker == 1
            },
        );
        assert_eq!(failed(result), (4, Failure::Steps));
        assert_eq!(asked, [1, 2]);
        assert!(census.calls().iter().all(|count| *count <= 1));
        assert_eq!(census.drops(), 9);
    }
}
