//! Invocation-local cooperative wall-time limit of one test case.
//!
//! The evaluator and the property sampler ask [`expired`] before each counted
//! step. Nothing here interrupts an operation between two steps.
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Clock = Arc<dyn Fn() -> Duration + Send + Sync>;

/// One deadline, shared with the evaluation threads of its case. Once it has
/// passed it stays passed, whatever the clock says later.
#[derive(Clone)]
pub(crate) struct Deadline {
    clock: Clock,
    at: Duration,
    passed: Arc<AtomicBool>,
}

impl Deadline {
    fn new(clock: Clock, at: Duration) -> Self {
        Self {
            clock,
            at,
            passed: Arc::default(),
        }
    }

    fn passed(&self) -> bool {
        if self.passed.load(Ordering::Relaxed) {
            return true;
        }
        let passed = (self.clock)() >= self.at;
        if passed {
            self.passed.store(true, Ordering::Relaxed);
        }
        passed
    }
}

thread_local! {
    /// Keeps a run without a deadline to one plain read for each step.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static DEADLINE: RefCell<Option<Deadline>> = const { RefCell::new(None) };
}

pub(crate) fn is_active() -> bool {
    ACTIVE.with(Cell::get)
}

pub(crate) fn expired() -> bool {
    is_active() && DEADLINE.with(|slot| slot.borrow().as_ref().is_some_and(Deadline::passed))
}

/// The deadline of this thread, for [`adopt`] in a thread that it starts.
pub(crate) fn current() -> Option<Deadline> {
    DEADLINE.with(|slot| slot.borrow().clone())
}

/// Use `deadline` for the rest of this thread.
pub(crate) fn adopt(deadline: Option<Deadline>) {
    replace(deadline);
}

fn replace(deadline: Option<Deadline>) -> Option<Deadline> {
    ACTIVE.with(|active| active.set(deadline.is_some()));
    DEADLINE.with(|slot| slot.replace(deadline))
}

fn within<T>(deadline: Deadline, run: impl FnOnce() -> T) -> T {
    struct Reset(Option<Deadline>);
    impl Drop for Reset {
        fn drop(&mut self) {
            replace(self.0.take());
        }
    }
    let _reset = Reset(replace(Some(deadline)));
    run()
}

pub(crate) fn with<T>(deadline: Instant, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let at = deadline.saturating_duration_since(start);
    within(Deadline::new(Arc::new(move || start.elapsed()), at), run)
}

/// How one case of a [`CaseBudget`] ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaseRun<T> {
    Finished(T),
    /// The limit passed before the case had ended. Its result is discarded.
    TimedOut,
    /// An earlier case timed out, so this one was never started.
    NotRun,
}

/// One wall-time limit for each of a sequence of cases. The first case that
/// exceeds it ends the sequence.
pub struct CaseBudget {
    clock: Clock,
    limit: Duration,
    stopped: Cell<bool>,
}

impl CaseBudget {
    /// A limit on the monotonic clock of the host.
    pub fn new(limit: Duration) -> Self {
        let start = Instant::now();
        Self::with_clock(limit, move || start.elapsed())
    }

    /// A limit on `clock`, which gives the time since any fixed moment.
    pub fn with_clock(
        limit: Duration,
        clock: impl Fn() -> Duration + Send + Sync + 'static,
    ) -> Self {
        Self {
            clock: Arc::new(clock),
            limit,
            stopped: Cell::new(false),
        }
    }

    pub fn limit(&self) -> Duration {
        self.limit
    }

    /// Run `case` from now until the limit. The clock is read once more when
    /// the case ends, so one operation that overran between two steps, and a
    /// case that ran out of steps at its deadline, both count as timed out.
    pub fn run<T>(&self, case: impl FnOnce() -> T) -> CaseRun<T> {
        if self.stopped.get() {
            return CaseRun::NotRun;
        }
        let at = (self.clock)().saturating_add(self.limit);
        let deadline = Deadline::new(Arc::clone(&self.clock), at);
        let value = within(deadline.clone(), case);
        if deadline.passed() {
            self.stopped.set(true);
            return CaseRun::TimedOut;
        }
        CaseRun::Finished(value)
    }
}
