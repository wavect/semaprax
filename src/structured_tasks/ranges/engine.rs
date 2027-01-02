//! In-place transform of prevalidated disjoint ranges of one owned buffer.
//!
//! The buffer is split into exclusive slices, one per job. Whole jobs are
//! distributed over at most `Config::workers` scoped evaluator threads, longest
//! first onto the least loaded worker. The caller only coordinates. Bytes are
//! overwritten where they are, and the payload is never copied.
//!
//! No worker touches a byte until every worker has started. A refused launch
//! aborts the started ones and returns `Error::Start`. Every thread is joined
//! before `run` returns. The buffer is published only on complete success, in
//! its original allocation. On any error it is dropped with its partial edits.
//!
//! After the join, the outcome is selected in this order:
//!
//! - Cancellation, which is observed before each byte and before publication.
//! - A panic that escaped a worker.
//! - The failure at the lowest byte index. Each worker visits its bytes in
//!   ascending order and stops only above a recorded failure, so every byte
//!   below the selected one was evaluated, whatever the completion order.

use super::*;
use crate::structured_tasks::startup::Startup;
use std::cmp::Reverse;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

const NO_FAILURE: usize = usize::MAX;

/// `jobs` must be sorted, disjoint and within `input`. Anything else fails
/// closed as `Error::OutOfBounds` before a thread starts.
pub(super) fn run<F>(
    config: Config,
    input: Vec<u8>,
    jobs: &[Job],
    cancel: &Cancellation,
    apply: F,
) -> Result<Vec<u8>, Error>
where
    F: Fn(&WorkerEvaluator, usize, usize, u8) -> Result<u8, Failure> + Sync,
{
    run_admitted(config, input, jobs, cancel, apply, |_| true)
}

/// `admit` is consulted before each thread launch. Returning `false` is
/// handled exactly like a launch refused by the operating system.
fn run_admitted<F, L>(
    config: Config,
    mut input: Vec<u8>,
    jobs: &[Job],
    cancel: &Cancellation,
    apply: F,
    mut admit: L,
) -> Result<Vec<u8>, Error>
where
    F: Fn(&WorkerEvaluator, usize, usize, u8) -> Result<u8, Failure> + Sync,
    L: FnMut(usize) -> bool,
{
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let pieces = carve(&mut input, jobs).ok_or(Error::OutOfBounds)?;
    let groups = balance(pieces, config.workers);
    let shared = Shared::new(cancel, &apply);
    let state = &shared;
    let panicked = std::thread::scope(|scope| {
        // Owned by this closure, so an unwind here also aborts the waiters
        // before the scope joins them.
        let gate = Startup::new();
        let mut handles = Vec::with_capacity(groups.len());
        let mut refused = false;
        for (worker, pieces) in groups.into_iter().enumerate() {
            if !admit(worker) {
                refused = true;
                break;
            }
            let waiter = gate.waiter();
            let launched =
                WorkerEvaluator::spawn_named(scope, "semaprax-byte-range", move |evaluator| {
                    if waiter.ready() {
                        state.work(evaluator, pieces);
                    }
                });
            match launched {
                Ok(handle) => handles.push(handle),
                Err(_) => {
                    refused = true;
                    break;
                }
            }
        }
        if refused {
            drop(gate);
        } else {
            gate.release();
        }
        let mut panicked = false;
        for handle in handles {
            panicked |= handle.join().is_err();
        }
        if refused {
            Err(Error::Start)
        } else {
            Ok(panicked)
        }
    })?;
    let failure = shared
        .failure
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if panicked {
        return Err(Error::ThreadPanicked);
    }
    match failure {
        Some((index, failure)) => Err(Error::Failed { index, failure }),
        None => Ok(input),
    }
}

/// Exclusive access to the bytes of one job.
struct Piece<'a> {
    start: usize,
    callback: usize,
    bytes: &'a mut [u8],
}

fn carve<'a>(input: &'a mut [u8], jobs: &[Job]) -> Option<Vec<Piece<'a>>> {
    let mut rest = input;
    let mut cursor = 0;
    let mut pieces = Vec::with_capacity(jobs.len());
    for job in jobs {
        let gap = job.bytes.start.checked_sub(cursor)?;
        let len = job.bytes.end.checked_sub(job.bytes.start)?;
        let (_, tail) = std::mem::take(&mut rest).split_at_mut_checked(gap)?;
        let (bytes, tail) = tail.split_at_mut_checked(len)?;
        pieces.push(Piece {
            start: job.bytes.start,
            callback: job.callback,
            bytes,
        });
        rest = tail;
        cursor = job.bytes.end;
    }
    Some(pieces)
}

/// Deterministic grouping. Each group is nonempty and ascending by position.
fn balance(mut pieces: Vec<Piece<'_>>, workers: usize) -> Vec<Vec<Piece<'_>>> {
    let count = workers.max(1).min(pieces.len());
    let mut groups: Vec<Vec<Piece<'_>>> = (0..count).map(|_| Vec::new()).collect();
    // The sort is stable, so equal lengths keep their buffer order.
    pieces.sort_by_key(|piece| Reverse(piece.bytes.len()));
    for piece in pieces {
        let lightest = groups.iter_mut().min_by_key(|group| {
            let load: usize = group.iter().map(|held| held.bytes.len()).sum();
            (load, group.len())
        });
        if let Some(group) = lightest {
            group.push(piece);
        }
    }
    for group in &mut groups {
        group.sort_by_key(|piece| piece.start);
    }
    groups
}

struct Shared<'a, F> {
    cancel: &'a Cancellation,
    apply: &'a F,
    /// Set when a worker unwinds, so its peers do not finish useless work.
    unwound: AtomicBool,
    lowest: AtomicUsize,
    failure: Mutex<Option<(usize, Failure)>>,
}

struct UnwindAlarm<'a>(&'a AtomicBool);

impl Drop for UnwindAlarm<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(true, Ordering::SeqCst);
        }
    }
}

impl<'a, F> Shared<'a, F> {
    fn new(cancel: &'a Cancellation, apply: &'a F) -> Self {
        Self {
            cancel,
            apply,
            unwound: AtomicBool::new(false),
            lowest: AtomicUsize::new(NO_FAILURE),
            failure: Mutex::new(None),
        }
    }

    fn halted(&self, index: usize) -> bool {
        self.cancel.is_cancelled()
            || self.unwound.load(Ordering::SeqCst)
            || index > self.lowest.load(Ordering::SeqCst)
    }

    fn fail(&self, index: usize, failure: Failure) {
        let mut held = self.failure.lock().unwrap_or_else(PoisonError::into_inner);
        if held.as_ref().is_none_or(|(lowest, _)| index < *lowest) {
            *held = Some((index, failure));
            self.lowest.store(index, Ordering::SeqCst);
        }
    }
}

impl<F> Shared<'_, F>
where
    F: Fn(&WorkerEvaluator, usize, usize, u8) -> Result<u8, Failure>,
{
    fn work(&self, evaluator: &WorkerEvaluator, pieces: Vec<Piece<'_>>) {
        let _alarm = UnwindAlarm(&self.unwound);
        for piece in pieces {
            for (offset, byte) in piece.bytes.iter_mut().enumerate() {
                let index = piece.start + offset;
                if self.halted(index) {
                    return;
                }
                match (self.apply)(evaluator, piece.callback, index, *byte) {
                    Ok(value) => *byte = value,
                    Err(failure) => {
                        self.fail(index, failure);
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::ops::Range;
    use std::sync::Condvar;
    use std::thread::ThreadId;
    use std::time::Duration;

    /// Upper bound on any wait. A missing peer fails the test, never hangs it.
    const PATIENCE: Duration = Duration::from_secs(20);

    fn config(workers: usize) -> Config {
        Config {
            workers,
            max_steps: 1,
        }
    }

    /// Callback indices follow the order of the ranges.
    fn jobs(ranges: &[Range<usize>]) -> Vec<Job> {
        ranges
            .iter()
            .enumerate()
            .map(|(callback, bytes)| Job {
                bytes: bytes.clone(),
                callback,
            })
            .collect()
    }

    #[derive(Default)]
    struct Meeting {
        arrived: Mutex<usize>,
        changed: Condvar,
    }

    impl Meeting {
        fn arrive(&self) {
            *self.arrived.lock().unwrap() += 1;
            self.changed.notify_all();
        }

        fn wait_for(&self, parties: usize) -> bool {
            let arrived = self.arrived.lock().unwrap();
            let (_guard, wait) = self
                .changed
                .wait_timeout_while(arrived, PATIENCE, |count| *count < parties)
                .unwrap();
            !wait.timed_out()
        }
    }

    #[test]
    fn disjoint_halves_overlap_in_time_and_keep_the_allocation() {
        let cancel = Cancellation::new();
        let mut input = Vec::with_capacity(32);
        input.extend(0..8_u8);
        let (address, capacity) = (input.as_ptr(), input.capacity());
        let meeting = Meeting::default();
        let threads = Mutex::new(HashSet::<ThreadId>::new());
        let output = run(
            config(2),
            input,
            &jobs(&[0..4, 4..8]),
            &cancel,
            |_, callback, index, byte| {
                threads.lock().unwrap().insert(std::thread::current().id());
                if index % 4 == 0 {
                    // Neither half proceeds until both hold their slices.
                    meeting.arrive();
                    if !meeting.wait_for(2) {
                        return Err(Failure::Rejected);
                    }
                }
                Ok(byte + if callback == 0 { 10 } else { 100 })
            },
        )
        .unwrap();
        assert_eq!(output, [10, 11, 12, 13, 104, 105, 106, 107]);
        assert_eq!(output.as_ptr(), address);
        assert_eq!(output.capacity(), capacity);
        let threads = threads.into_inner().unwrap();
        assert_eq!(threads.len(), 2);
        assert!(!threads.contains(&std::thread::current().id()));
    }

    #[test]
    fn carved_pieces_alias_the_original_addresses() {
        let mut input = vec![0_u8; 10];
        let base = input.as_ptr();
        let pieces = carve(&mut input, &jobs(&[1..3, 3..4, 7..10])).unwrap();
        let seen: Vec<_> = pieces
            .iter()
            .map(|piece| (piece.start, piece.bytes.len(), piece.bytes.as_ptr()))
            .collect();
        assert_eq!(
            seen,
            [
                (1, 2, base.wrapping_add(1)),
                (3, 1, base.wrapping_add(3)),
                (7, 3, base.wrapping_add(7)),
            ]
        );
    }

    #[test]
    fn groups_are_balanced_by_bytes_nonempty_and_ascending() {
        let mut input = vec![0_u8; 20];
        let pieces = carve(&mut input, &jobs(&[0..2, 2..12, 12..15, 15..20])).unwrap();
        let starts: Vec<Vec<usize>> = balance(pieces, 2)
            .iter()
            .map(|group| group.iter().map(|piece| piece.start).collect())
            .collect();
        assert_eq!(starts, [vec![2], vec![0, 12, 15]]);

        let pieces = carve(&mut input, &jobs(&[0..1, 5..9])).unwrap();
        let groups = balance(pieces, 4);
        assert_eq!(groups.len(), 2);
        assert!(groups.iter().all(|group| group.len() == 1));
    }

    #[test]
    fn every_worker_count_matches_serial_and_preserves_gaps() {
        let cancel = Cancellation::new();
        let ranges = [1..2, 2..9, 12..40, 40..41, 60..64];
        let input: Vec<u8> = (0..70).collect();
        let transform = |callback: usize, index: usize, byte: u8| {
            byte.wrapping_mul(3)
                .wrapping_add((callback * 17 + index) as u8)
        };
        let mut expected = input.clone();
        for (callback, range) in ranges.iter().enumerate() {
            for index in range.clone() {
                expected[index] = transform(callback, index, expected[index]);
            }
        }
        for workers in 1..=4 {
            let calls = AtomicUsize::new(0);
            let output = run(
                config(workers),
                input.clone(),
                &jobs(&ranges),
                &cancel,
                |_, callback, index, byte| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(transform(callback, index, byte))
                },
            );
            assert_eq!(output, Ok(expected.clone()), "workers {workers}");
            assert_eq!(calls.load(Ordering::SeqCst), 41);
        }
    }

    #[test]
    fn empty_work_returns_the_input_without_a_thread() {
        let cancel = Cancellation::new();
        for input in [Vec::new(), vec![1, 2, 3]] {
            let address = input.as_ptr();
            let expected = input.clone();
            let output = run_admitted(
                config(4),
                input,
                &[],
                &cancel,
                |_, _, _, _| Err(Failure::Rejected),
                |_| panic!("no launch expected"),
            )
            .unwrap();
            assert_eq!(output, expected);
            assert_eq!(output.as_ptr(), address);
        }
    }

    #[test]
    fn many_jobs_reuse_a_bounded_set_of_threads() {
        let cancel = Cancellation::new();
        let ranges: Vec<_> = (0..64).map(|index| index..index + 1).collect();
        let threads = Mutex::new(HashSet::<ThreadId>::new());
        let mut asked = Vec::new();
        let output = run_admitted(
            config(3),
            vec![0; 64],
            &jobs(&ranges),
            &cancel,
            |_, _, _, byte| {
                threads.lock().unwrap().insert(std::thread::current().id());
                Ok(byte + 1)
            },
            |worker| {
                asked.push(worker);
                true
            },
        );
        assert_eq!(output, Ok(vec![1; 64]));
        assert_eq!(asked, [0, 1, 2]);
        assert_eq!(threads.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_refused_launch_at_any_position_runs_no_callback() {
        let cancel = Cancellation::new();
        for denied in 0..4 {
            let calls = AtomicUsize::new(0);
            let mut asked = Vec::new();
            let output = run_admitted(
                config(4),
                vec![0; 8],
                &jobs(&[0..2, 2..4, 4..6, 6..8]),
                &cancel,
                |_, _, _, byte| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(byte)
                },
                |worker| {
                    asked.push(worker);
                    worker != denied
                },
            );
            assert_eq!(output, Err(Error::Start));
            assert_eq!(asked, (0..=denied).collect::<Vec<_>>());
            assert_eq!(calls.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn an_earlier_failure_replaces_a_later_one() {
        let cancel = Cancellation::new();
        for _ in 0..16 {
            let later = Meeting::default();
            let output = run(
                config(2),
                vec![0; 8],
                &jobs(&[0..4, 4..8]),
                &cancel,
                |_, _, index, byte| match index {
                    1 => {
                        assert!(later.wait_for(1));
                        Err(Failure::Steps)
                    }
                    5 => {
                        later.arrive();
                        Err(Failure::Depth)
                    }
                    _ => Ok(byte),
                },
            );
            assert_eq!(
                output,
                Err(Error::Failed {
                    index: 1,
                    failure: Failure::Steps
                })
            );
        }
    }

    #[test]
    fn a_recorded_failure_halts_only_higher_indices() {
        let cancel = Cancellation::new();
        let shared = Shared::new(&cancel, &());
        shared.fail(5, Failure::Depth);
        assert!(!shared.halted(1));
        assert!(!shared.halted(5));
        assert!(shared.halted(6));
        shared.fail(1, Failure::Steps);
        shared.fail(3, Failure::TooLarge);
        assert!(shared.halted(2));
        assert_eq!(
            shared.failure.into_inner().unwrap(),
            Some((1, Failure::Steps))
        );
    }

    #[test]
    fn a_failure_stops_its_worker_at_that_byte() {
        let cancel = Cancellation::new();
        let calls = Mutex::new(Vec::new());
        let output = run(
            config(1),
            vec![0; 9],
            &jobs(&[0..2, 3..6, 7..9]),
            &cancel,
            |_, _, index, byte| {
                calls.lock().unwrap().push(index);
                if index == 4 {
                    Err(Failure::Steps)
                } else {
                    Ok(byte)
                }
            },
        );
        assert_eq!(
            output,
            Err(Error::Failed {
                index: 4,
                failure: Failure::Steps
            })
        );
        assert_eq!(calls.into_inner().unwrap(), [0, 1, 3, 4]);
    }

    #[test]
    fn prior_cancellation_launches_nothing() {
        let cancel = Cancellation::new();
        cancel.cancel();
        let output = run_admitted(
            config(2),
            vec![0; 2],
            &jobs(&[0..1, 1..2]),
            &cancel,
            |_, _, _, byte| Ok(byte),
            |_| panic!("no launch expected"),
        );
        assert_eq!(output, Err(Error::Cancelled));
    }

    #[test]
    fn cancellation_during_overlapping_work_stops_both_workers() {
        let cancel = Cancellation::new();
        let calls = AtomicUsize::new(0);
        let (started, cancelled) = (Meeting::default(), Meeting::default());
        let output = run(
            config(2),
            vec![0; 8],
            &jobs(&[0..4, 4..8]),
            &cancel,
            |_, callback, _, byte| {
                calls.fetch_add(1, Ordering::SeqCst);
                started.arrive();
                assert!(started.wait_for(2));
                if callback == 0 {
                    cancel.cancel();
                    cancelled.arrive();
                }
                assert!(cancelled.wait_for(1));
                Ok(byte)
            },
        );
        assert_eq!(output, Err(Error::Cancelled));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn cancellation_wins_over_a_failure_and_a_complete_result() {
        for fails in [true, false] {
            let cancel = Cancellation::new();
            let output = run(
                config(1),
                vec![0; 2],
                &jobs(std::slice::from_ref(&(0..2))),
                &cancel,
                |_, _, index, byte| {
                    if index == 1 {
                        cancel.cancel();
                        if fails {
                            return Err(Failure::Steps);
                        }
                    }
                    Ok(byte)
                },
            );
            assert_eq!(output, Err(Error::Cancelled));
        }
    }

    #[test]
    fn an_escaped_panic_is_reported_after_all_workers_join() {
        let cancel = Cancellation::new();
        for workers in [1, 2] {
            let active = AtomicUsize::new(0);
            let output = run(
                config(workers),
                vec![0; 8],
                &jobs(&[0..4, 4..8]),
                &cancel,
                |_, _, index, byte| {
                    assert!(index != 2, "deliberate test panic");
                    active.fetch_add(1, Ordering::SeqCst);
                    std::thread::yield_now();
                    active.fetch_sub(1, Ordering::SeqCst);
                    Ok(byte)
                },
            );
            assert_eq!(output, Err(Error::ThreadPanicked));
            assert_eq!(active.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn malformed_jobs_fail_closed_before_launch() {
        let cancel = Cancellation::new();
        let reversed = Range { start: 3, end: 1 };
        for ranges in [
            [0..3, 2..4],
            [2..4, 0..1],
            [0..1, 1..5],
            [0..1, 5..6],
            [0..1, reversed],
        ] {
            let output = run_admitted(
                config(2),
                vec![0; 4],
                &jobs(&ranges),
                &cancel,
                |_, _, _, byte| Ok(byte),
                |_| panic!("no launch expected"),
            );
            assert_eq!(output, Err(Error::OutOfBounds));
        }
    }
}
