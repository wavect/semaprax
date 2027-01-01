//! Host-controlled, synchronous, one-shot approval for an already checked request.

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use super::{valid_label, Refusal, Request};

/// A host-selected operation and its trusted sink. The sink owns any secret.
pub struct Broker<'a> {
    reference: String,
    consumer: String,
    operation: String,
    sink: &'a dyn Fn(&Request) -> bool,
    identity: Rc<()>,
    revoked: Cell<bool>,
    busy: Cell<bool>,
    last_tick: Cell<Option<u64>>,
}

/// An opaque approval bound to one broker and one exact checked request.
pub struct Approval {
    identity: Rc<()>,
    request: Request,
    issued: u64,
    state: ApprovalState,
}

#[derive(Clone, Copy)]
enum ApprovalState {
    Active,
    Cancelled,
    Used,
}

struct BusyGuard<'a>(&'a Cell<bool>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl<'a> Broker<'a> {
    pub fn new(
        reference: &str,
        consumer: &str,
        operation: &str,
        sink: &'a dyn Fn(&Request) -> bool,
    ) -> Result<Self, Refusal> {
        if !valid_label(reference) || !valid_label(consumer) || !valid_label(operation) {
            return Err(Refusal::Invalid);
        }
        Ok(Self {
            reference: reference.to_owned(),
            consumer: consumer.to_owned(),
            operation: operation.to_owned(),
            sink,
            identity: Rc::new(()),
            revoked: Cell::new(false),
            busy: Cell::new(false),
            last_tick: Cell::new(None),
        })
    }

    fn enter(&self) -> Result<BusyGuard<'_>, Refusal> {
        if self.busy.replace(true) {
            return Err(Refusal::Busy);
        }
        Ok(BusyGuard(&self.busy))
    }

    fn check_tick(&self, now: u64) -> Result<(), Refusal> {
        if self.last_tick.get().is_some_and(|last| now < last) {
            return Err(Refusal::Expired);
        }
        self.last_tick.set(Some(now));
        Ok(())
    }

    pub fn approve(
        &self,
        request: &Request,
        now: u64,
        authorize: impl FnOnce(&Request) -> bool,
    ) -> Result<Approval, Refusal> {
        let _guard = self.enter()?;
        if self.revoked.get() {
            return Err(Refusal::Revoked);
        }
        self.check_tick(now)?;
        if now >= request.expires {
            return Err(Refusal::Expired);
        }
        if request.reference != self.reference
            || request.consumer != self.consumer
            || request.operation != self.operation
        {
            return Err(Refusal::Denied);
        }
        let authorized = authorize(request);
        if self.revoked.get() {
            return Err(Refusal::Revoked);
        }
        if !authorized {
            return Err(Refusal::Denied);
        }
        Ok(Approval {
            identity: Rc::clone(&self.identity),
            request: request.clone(),
            issued: now,
            state: ApprovalState::Active,
        })
    }

    pub fn perform(
        &self,
        approval: &mut Approval,
        current: &Request,
        now: u64,
    ) -> Result<(), Refusal> {
        let _guard = self.enter()?;
        match approval.state {
            ApprovalState::Cancelled => return Err(Refusal::Cancelled),
            ApprovalState::Used => return Err(Refusal::Used),
            ApprovalState::Active => approval.state = ApprovalState::Used,
        }
        if self.revoked.get() {
            return Err(Refusal::Revoked);
        }
        self.check_tick(now)?;
        if now < approval.issued || now >= approval.request.expires {
            return Err(Refusal::Expired);
        }
        if !Rc::ptr_eq(&self.identity, &approval.identity) || current != &approval.request {
            return Err(Refusal::Denied);
        }
        if !(self.sink)(current) {
            return Err(Refusal::Sink);
        }
        Ok(())
    }

    /// Permanently disables this broker, including outstanding approvals.
    pub fn revoke(&self) {
        self.revoked.set(true);
    }
}

impl Approval {
    /// Permanently invalidates an unused approval.
    pub fn cancel(&mut self) {
        if matches!(self.state, ApprovalState::Active) {
            self.state = ApprovalState::Cancelled;
        }
    }
}

impl fmt::Debug for Broker<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Broker([redacted])")
    }
}

impl fmt::Debug for Approval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Approval([redacted])")
    }
}
