//! Bounded lanes between pipeline stages.
//!
//! Each lane bounds queued messages and queued bytes. A send commits when the
//! value enters its lane under the hub lock. Before that point the sender keeps
//! the value and gets it back on refusal. Blocked calls park on a condition
//! variable whose predicate changes only under the same lock, so a wakeup
//! cannot be lost. Values are never dropped while a lock is held.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A hub that cancellation can stop without knowing its message type.
trait Retire: Send + Sync {
    /// Refuse further work, wake every waiter and hand back pending values
    /// for the caller to drop once it holds no lock.
    fn retire(&self) -> Box<dyn Any + Send>;
}

#[derive(Default)]
struct Signal {
    cancelled: AtomicBool,
    /// Lock order: this registry first, then a hub's state. No hub operation
    /// takes the registry while it holds its state.
    hubs: Mutex<Vec<Weak<dyn Retire>>>,
}

/// One-shot cancellation shared by every hub of a pipeline run.
#[derive(Clone, Default)]
pub struct Cancellation(Arc<Signal>);

impl Cancellation {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stop all registered hubs. When this returns, no hub accepts or yields
    /// another value and every pending value has been dropped or is being
    /// dropped by the first canceller.
    pub fn cancel(&self) {
        let mut hubs = lock(&self.0.hubs);
        self.0.cancelled.store(true, Ordering::Release);
        let discarded: Vec<_> = std::mem::take(&mut *hubs)
            .into_iter()
            .filter_map(|hub| hub.upgrade())
            .map(|hub| hub.retire())
            .collect();
        drop(hubs);
        drop(discarded);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }
}

/// Counters for one hub. Peaks are the largest value seen in any single lane.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub peak_messages: usize,
    pub peak_bytes: usize,
    /// Values committed to a lane. Refused sends are not counted.
    pub sent: usize,
    pub received: usize,
    /// Committed values dropped by cancellation.
    pub discarded: usize,
    /// Calls that had to block, counted once per call.
    pub waits: usize,
}

struct Lane<T> {
    queue: VecDeque<(T, usize)>,
    bytes: usize,
    closed: bool,
}

struct State<T> {
    lanes: Vec<Lane<T>>,
    /// Lane that `select` examines first.
    next: usize,
    cancelled: bool,
    stats: Stats,
}

impl<T> State<T> {
    fn take(&mut self, lane: usize) -> Option<T> {
        let source = &mut self.lanes[lane];
        let (value, bytes) = source.queue.pop_front()?;
        source.bytes -= bytes;
        self.stats.received += 1;
        Some(value)
    }
}

#[derive(Default)]
struct LaneSignal {
    space: Condvar,
    items: Condvar,
}

struct Shared<T> {
    state: Mutex<State<T>>,
    signals: Vec<LaneSignal>,
    /// Signals `select`, which waits on all lanes at once.
    ready: Condvar,
    capacity: usize,
    byte_limit: usize,
}

impl<T> Shared<T> {
    /// Park once, counting only the first wait of a call.
    fn park<'a>(
        condition: &Condvar,
        mut state: MutexGuard<'a, State<T>>,
        waited: &mut bool,
    ) -> MutexGuard<'a, State<T>> {
        if !std::mem::replace(waited, true) {
            state.stats.waits += 1;
        }
        condition
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Send + 'static> Retire for Shared<T> {
    fn retire(&self) -> Box<dyn Any + Send> {
        let mut state = lock(&self.state);
        state.cancelled = true;
        let mut pending = Vec::new();
        for lane in &mut state.lanes {
            lane.bytes = 0;
            pending.extend(std::mem::take(&mut lane.queue));
        }
        state.stats.discarded += pending.len();
        drop(state);
        for signal in &self.signals {
            signal.space.notify_all();
            signal.items.notify_all();
        }
        self.ready.notify_all();
        Box::new(pending)
    }
}

/// A fixed set of bounded lanes. Limits are validated by the pipeline.
pub(super) struct Hub<T>(Arc<Shared<T>>);

impl<T: Send + 'static> Hub<T> {
    pub(super) fn new(
        lanes: usize,
        capacity: usize,
        byte_limit: usize,
        cancel: &Cancellation,
    ) -> Self {
        let mut registry = lock(&cancel.0.hubs);
        // Registering under the lock that `cancel` holds means a hub is either
        // retired by that call or starts out cancelled.
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                lanes: (0..lanes)
                    .map(|_| Lane {
                        queue: VecDeque::with_capacity(capacity),
                        bytes: 0,
                        closed: false,
                    })
                    .collect(),
                next: 0,
                cancelled: cancel.is_cancelled(),
                stats: Stats::default(),
            }),
            signals: (0..lanes).map(|_| LaneSignal::default()).collect(),
            ready: Condvar::new(),
            capacity,
            byte_limit,
        });
        if !cancel.is_cancelled() {
            registry.retain(|hub| hub.strong_count() > 0);
            let hub = Arc::downgrade(&shared);
            registry.push(hub);
        }
        drop(registry);
        Self(shared)
    }

    /// Commit `value` to `lane`, blocking while the lane is full. A closed
    /// lane, cancellation or a charge that can never fit returns the value.
    pub(super) fn send(&self, lane: usize, value: T, bytes: usize) -> Result<(), T> {
        let shared = &*self.0;
        if bytes > shared.byte_limit {
            return Err(value);
        }
        let signal = &shared.signals[lane];
        let mut waited = false;
        let mut state = lock(&shared.state);
        loop {
            let target = &state.lanes[lane];
            if state.cancelled || target.closed {
                return Err(value);
            }
            if target.queue.len() < shared.capacity && bytes <= shared.byte_limit - target.bytes {
                break;
            }
            state = Shared::park(&signal.space, state, &mut waited);
        }
        let target = &mut state.lanes[lane];
        target.queue.push_back((value, bytes));
        target.bytes += bytes;
        let (messages, queued) = (target.queue.len(), target.bytes);
        let stats = &mut state.stats;
        stats.sent += 1;
        stats.peak_messages = stats.peak_messages.max(messages);
        stats.peak_bytes = stats.peak_bytes.max(queued);
        drop(state);
        signal.items.notify_all();
        shared.ready.notify_all();
        Ok(())
    }

    /// Take the next value of one lane. `None` means drained EOF or cancelled.
    pub(super) fn receive(&self, lane: usize) -> Option<T> {
        let shared = &*self.0;
        let signal = &shared.signals[lane];
        let mut waited = false;
        let mut state = lock(&shared.state);
        loop {
            if state.cancelled {
                return None;
            }
            if let Some(value) = state.take(lane) {
                drop(state);
                signal.space.notify_all();
                return Some(value);
            }
            if state.lanes[lane].closed {
                return None;
            }
            state = Shared::park(&signal.items, state, &mut waited);
        }
    }

    /// Take a value from the next ready lane in rotation. A lane that stays
    /// ready is passed over at most once per other ready lane.
    pub(super) fn select(&self) -> Option<(usize, T)> {
        let shared = &*self.0;
        let count = shared.signals.len();
        let mut waited = false;
        let mut state = lock(&shared.state);
        loop {
            if state.cancelled {
                return None;
            }
            for offset in 0..count {
                let lane = (state.next + offset) % count;
                if let Some(value) = state.take(lane) {
                    state.next = (lane + 1) % count;
                    drop(state);
                    shared.signals[lane].space.notify_all();
                    return Some((lane, value));
                }
            }
            if state.lanes.iter().all(|lane| lane.closed) {
                return None;
            }
            state = Shared::park(&shared.ready, state, &mut waited);
        }
    }

    /// End a lane. Queued values stay receivable and later sends are refused.
    pub(super) fn close(&self, lane: usize) {
        lock(&self.0.state).lanes[lane].closed = true;
        let signal = &self.0.signals[lane];
        signal.space.notify_all();
        signal.items.notify_all();
        self.0.ready.notify_all();
    }

    pub(super) fn stats(&self) -> Stats {
        lock(&self.0.state).stats.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::thread;
    use std::time::{Duration, Instant};

    struct Counted(usize, Arc<AtomicUsize>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.1.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// `waits` rises under the lock that parking releases, so reaching `count`
    /// proves the calls are parked. Cancels before failing so scopes can join.
    fn until_parked<T: Send + 'static>(hub: &Hub<T>, count: usize, cancel: &Cancellation) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while hub.stats().waits < count {
            if Instant::now() > deadline {
                cancel.cancel();
                panic!("call did not park");
            }
            thread::yield_now();
        }
    }

    #[test]
    fn cancel_returns_blocked_value_and_drops_pending_once() {
        let cancel = Cancellation::new();
        let drops = Arc::new(AtomicUsize::new(0));
        let hub = Hub::new(1, 1, 8, &cancel);
        assert!(hub.send(0, Counted(0, drops.clone()), 1).is_ok());
        thread::scope(|scope| {
            let blocked = scope.spawn(|| hub.send(0, Counted(1, drops.clone()), 1));
            until_parked(&hub, 1, &cancel);
            cancel.clone().cancel();
            let kept = blocked.join().unwrap().expect_err("send was refused");
            assert_eq!((kept.0, drops.load(Ordering::SeqCst)), (1, 1));
        });
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        cancel.cancel();
        assert!(cancel.is_cancelled());
        assert!(hub.receive(0).is_none());
        let stats = hub.stats();
        assert_eq!((stats.sent, stats.received, stats.discarded), (1, 0, 1));
    }

    #[test]
    fn cancel_wakes_receivers_of_every_hub() {
        let cancel = Cancellation::new();
        let inbox = Hub::<u8>::new(2, 1, 1, &cancel);
        let results = Hub::<u8>::new(2, 1, 1, &cancel);
        thread::scope(|scope| {
            let worker = scope.spawn(|| inbox.receive(1));
            let consumer = scope.spawn(|| results.select());
            until_parked(&inbox, 1, &cancel);
            until_parked(&results, 1, &cancel);
            cancel.cancel();
            assert_eq!(worker.join().unwrap(), None);
            assert_eq!(consumer.join().unwrap(), None);
        });
        let late = Hub::new(1, 1, 1, &cancel);
        assert_eq!(late.send(0, 7_u8, 1), Err(7));
        assert_eq!(late.select(), None);
    }

    #[test]
    fn byte_limit_blocks_before_message_capacity() {
        let cancel = Cancellation::new();
        let hub = Hub::new(1, 4, 10, &cancel);
        assert_eq!(hub.send(0, 0, 11), Err(0));
        assert_eq!(hub.send(0, 1, 4), Ok(()));
        assert_eq!(hub.send(0, 2, 4), Ok(()));
        thread::scope(|scope| {
            let blocked = scope.spawn(|| hub.send(0, 3, 10));
            until_parked(&hub, 1, &cancel);
            // The first receive wakes the sender without making enough room.
            assert_eq!(hub.receive(0), Some(1));
            assert_eq!(hub.receive(0), Some(2));
            assert_eq!(blocked.join().unwrap(), Ok(()));
        });
        assert_eq!(hub.receive(0), Some(3));
        let expected = Stats {
            peak_messages: 2,
            peak_bytes: 10,
            sent: 3,
            received: 3,
            discarded: 0,
            waits: 1,
        };
        assert_eq!(hub.stats(), expected);
    }

    #[test]
    fn close_drains_then_ends_and_wakes_waiters() {
        let cancel = Cancellation::new();
        let hub = Hub::new(2, 1, 1, &cancel);
        assert_eq!(hub.send(0, 1, 1), Ok(()));
        thread::scope(|scope| {
            let blocked = scope.spawn(|| hub.send(0, 2, 1));
            let waiting = scope.spawn(|| hub.receive(1));
            until_parked(&hub, 2, &cancel);
            hub.close(0);
            hub.close(1);
            assert_eq!(blocked.join().unwrap(), Err(2));
            assert_eq!(waiting.join().unwrap(), None);
        });
        assert_eq!(hub.select(), Some((0, 1)));
        assert_eq!(hub.select(), None);
        assert!(!cancel.is_cancelled());
    }

    #[test]
    fn select_rotates_past_a_hot_lane() {
        let hub = Hub::new(3, 8, 8, &Cancellation::new());
        for value in 0..4 {
            assert_eq!(hub.send(0, value, 1), Ok(()));
        }
        assert_eq!(hub.send(1, 10, 1), Ok(()));
        assert_eq!(hub.send(2, 20, 1), Ok(()));
        let mut order = Vec::new();
        for _ in 0..3 {
            order.push(hub.select().unwrap());
            // Lane 0 is refilled after every take and still cannot monopolize.
            assert_eq!(hub.send(0, 9, 1), Ok(()));
        }
        assert_eq!(order, [(0, 0), (1, 10), (2, 20)]);
        assert_eq!(hub.select(), Some((0, 1)));
    }

    #[test]
    fn dropping_a_discarded_value_may_reenter_cancellation() {
        struct Reenter(Cancellation);
        impl Drop for Reenter {
            fn drop(&mut self) {
                self.0.cancel();
            }
        }
        let cancel = Cancellation::new();
        let hub = Hub::new(1, 1, 1, &cancel);
        assert!(hub.send(0, Reenter(cancel.clone()), 1).is_ok());
        cancel.cancel();
        assert_eq!(hub.stats().discarded, 1);
    }

    #[test]
    fn repeated_wakeup_races_neither_lose_nor_duplicate() {
        const PER_LANE: usize = 8;
        for round in 0..400 {
            let cancel = Cancellation::new();
            let drops = Arc::new(AtomicUsize::new(0));
            let made = AtomicUsize::new(0);
            let hub = Hub::new(2, 1, 1, &cancel);
            let mut seen = [0; 2];
            thread::scope(|scope| {
                for lane in 0..2 {
                    let (hub, drops, made) = (&hub, &drops, &made);
                    scope.spawn(move || {
                        for index in 0..PER_LANE {
                            made.fetch_add(1, Ordering::SeqCst);
                            if hub.send(lane, Counted(index, drops.clone()), 1).is_err() {
                                break;
                            }
                        }
                        hub.close(lane);
                    });
                }
                if round % 2 == 1 {
                    scope.spawn(|| cancel.cancel());
                }
                while let Some((lane, value)) = hub.select() {
                    // Continue draining on a mismatch so the scope can join.
                    if value.0 == seen[lane] {
                        seen[lane] += 1;
                    }
                }
            });
            let stats = hub.stats();
            assert_eq!(stats.sent, stats.received + stats.discarded);
            assert_eq!(stats.received, seen[0] + seen[1]);
            assert_eq!(stats.peak_messages, stats.peak_bytes);
            assert!(stats.peak_messages <= 1);
            assert_eq!(drops.load(Ordering::SeqCst), made.into_inner());
            if round % 2 == 0 {
                assert_eq!(seen, [PER_LANE; 2]);
            }
        }
    }
}
