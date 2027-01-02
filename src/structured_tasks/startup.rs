//! A launch decision shared by scoped workers. Only the launching thread
//! owns the gate. If it unwinds, parked and late workers both see an abort.
use std::sync::{Arc, Condvar, Mutex};

#[derive(PartialEq)]
enum Decision {
    Pending,
    Released,
    Aborted,
}

struct State {
    decision: Mutex<Decision>,
    changed: Condvar,
}

pub(super) struct Startup(Arc<State>);
pub(super) struct Waiter(Arc<State>);

impl Startup {
    pub(super) fn new() -> Self {
        Self(Arc::new(State {
            decision: Mutex::new(Decision::Pending),
            changed: Condvar::new(),
        }))
    }

    pub(super) fn waiter(&self) -> Waiter {
        Waiter(self.0.clone())
    }

    pub(super) fn release(self) {
        self.decide(Decision::Released);
    }

    fn decide(&self, next: Decision) {
        let mut decision = self.0.decision.lock().unwrap_or_else(|e| e.into_inner());
        if *decision == Decision::Pending {
            *decision = next;
            self.0.changed.notify_all();
        }
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        self.decide(Decision::Aborted);
    }
}

impl Waiter {
    pub(super) fn ready(self) -> bool {
        let lock = self.0.decision.lock().unwrap_or_else(|e| e.into_inner());
        let decision = self
            .0
            .changed
            .wait_while(lock, |d| *d == Decision::Pending)
            .unwrap_or_else(|e| e.into_inner());
        *decision == Decision::Released
    }
}
