//! A scoped FIFO for a checked Project reducer. Only the worker may
//! advance state. Concurrent senders can append scalar messages, and the
//! owner's exclusive borrow separates each dispatch from admission.
//!
//! A sender cannot survive the worker that owns its queue.
//! ```compile_fail,E0521
//! use semaprax::structured_tasks::mailbox::{Config, Service};
//! fn escape(service: &Service<'_>, config: Config) {
//!     let mut escaped = None;
//!     service.run(config, |worker| escaped = Some(worker.sender(0))).unwrap();
//!     escaped.unwrap().try_send(1).unwrap();
//! }
//! ```

mod handler;
mod timed;

pub use timed::{Client, Pending};

use crate::conformance::NormalizedStatus;
use crate::diagnostic::Diagnostic;
use crate::project::ProjectRevision;
use handler::Handler;
use std::collections::VecDeque;
use std::sync::Mutex;

const SEND_LIMIT: u32 = 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    Interpreter,
    Native,
    Web,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Policy {
    Stop,
    Restart { limit: u8 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub initial: i64,
    pub capacity: usize,
    pub policy: Policy,
    pub max_steps: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidConfig,
    WorkerStart,
    ReplayMismatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reject {
    Full,
    Closed,
    Limit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    Language(NormalizedStatus),
    Steps,
    Depth,
    Rejected,
    Panicked,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    Committed(i64),
    Failed(Failure),
    Stopped,
    Cancelled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reply {
    pub ticket: u32,
    pub sender: u8,
    pub generation: u8,
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Send { sender: u8, message: i64 },
    Step,
    Close,
    Cancel,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Report {
    pub revision: String,
    pub handler: String,
    pub config: Config,
    pub actions: Vec<Action>,
    pub replies: Vec<Reply>,
    pub state: i64,
    pub generation: u8,
}

struct Envelope {
    ticket: u32,
    sender: u8,
    message: i64,
}

#[derive(Default)]
struct Inbox {
    closed: bool,
    next: u32,
    pending: VecDeque<Envelope>,
    actions: Vec<Action>,
}

/// A sender can move to a scoped thread. Its only authority is enqueueing
/// a scalar under the supplied label. Labels do not authenticate callers.
pub struct Sender<'a> {
    inbox: &'a Mutex<Inbox>,
    capacity: usize,
    id: u8,
}

impl Sender<'_> {
    /// Serializes competing sends, but never waits for a slot to open.
    pub fn try_send(&self, message: i64) -> Result<u32, Reject> {
        let mut inbox = self.inbox.lock().expect("mailbox sender panicked");
        inbox.submit(self.id, message, self.capacity)
    }
}

impl Inbox {
    fn submit(&mut self, sender: u8, message: i64, capacity: usize) -> Result<u32, Reject> {
        if self.closed {
            return Err(Reject::Closed);
        }
        if self.next == SEND_LIMIT {
            return Err(Reject::Limit);
        }
        if self.pending.len() == capacity {
            return Err(Reject::Full);
        }
        let ticket = self.next;
        self.next += 1;
        self.pending.push_back(Envelope {
            ticket,
            sender,
            message,
        });
        self.actions.push(Action::Send { sender, message });
        Ok(ticket)
    }
}

pub struct Worker<'a> {
    handler: &'a Handler<'a>,
    config: Config,
    inbox: Mutex<Inbox>,
    replies: Vec<Reply>,
    state: i64,
    generation: u8,
}

impl Worker<'_> {
    pub fn sender(&self, id: u8) -> Sender<'_> {
        Sender {
            inbox: &self.inbox,
            capacity: self.config.capacity,
            id,
        }
    }

    fn inbox(&mut self) -> &mut Inbox {
        self.inbox.get_mut().expect("mailbox sender panicked")
    }

    pub fn close(&mut self) {
        let inbox = self.inbox();
        if !inbox.closed {
            inbox.closed = true;
            inbox.actions.push(Action::Close);
        }
    }

    pub fn cancel(&mut self) {
        let inbox = self.inbox();
        if !inbox.closed || !inbox.pending.is_empty() {
            inbox.actions.push(Action::Cancel);
            self.flush(Outcome::Cancelled);
        }
    }

    fn flush(&mut self, reason: Outcome) {
        self.inbox().closed = true;
        while let Some(item) = self.inbox().pending.pop_front() {
            self.reply(item, reason.clone());
        }
    }

    fn reply(&mut self, item: Envelope, outcome: Outcome) {
        self.replies.push(Reply {
            ticket: item.ticket,
            sender: item.sender,
            generation: self.generation,
            outcome,
        });
    }

    /// Runs one complete transition, including any restart or shutdown.
    pub fn step(&mut self) -> bool {
        if self.inbox().pending.is_empty() {
            return false;
        }
        self.inbox().actions.push(Action::Step);
        self.dispatch();
        true
    }

    fn dispatch(&mut self) {
        let item = self.inbox().pending.pop_front().expect("nonempty mailbox");
        let candidate = self
            .handler
            .apply(self.state, item.message, self.config.max_steps);
        self.settle(item, candidate);
    }

    fn settle(&mut self, item: Envelope, candidate: Result<i64, Failure>) {
        match candidate {
            Ok(candidate) => {
                self.state = candidate;
                self.reply(item, Outcome::Committed(candidate));
            }
            Err(failure) => {
                self.reply(item, Outcome::Failed(failure));
                match self.config.policy {
                    Policy::Restart { limit } if self.generation < limit => self.generation += 1,
                    _ => self.flush(Outcome::Stopped),
                }
            }
        }
    }
}

pub struct Service<'a> {
    revision: &'a str,
    handler: Handler<'a>,
}

impl<'a> Service<'a> {
    pub fn prepare(
        revision: &'a ProjectRevision,
        id: &str,
        target: Target,
    ) -> Result<Self, Vec<Diagnostic>> {
        Ok(Self {
            revision: revision.project_revision(),
            handler: Handler::prepare(revision, id, target)?,
        })
    }

    /// The callback owns scheduling until it returns, then all accepted
    /// messages drain in ticket order. Unwinding drops the private scope.
    pub fn run(&self, config: Config, body: impl FnOnce(&mut Worker<'_>)) -> Result<Report, Error> {
        if !(1..=64).contains(&config.capacity)
            || !(1..=1_000_000).contains(&config.max_steps)
            || matches!(config.policy, Policy::Restart{limit} if !(1..=16).contains(&limit))
        {
            return Err(Error::InvalidConfig);
        }
        let mut worker = Worker {
            handler: &self.handler,
            config,
            inbox: Mutex::default(),
            replies: Vec::new(),
            state: config.initial,
            generation: 0,
        };
        body(&mut worker);
        worker.inbox().closed = true;
        while !worker.inbox().pending.is_empty() {
            worker.dispatch();
        }
        Ok(Report {
            revision: self.revision.to_owned(),
            handler: self.handler.id().to_owned(),
            config,
            actions: worker
                .inbox
                .into_inner()
                .expect("mailbox sender panicked")
                .actions,
            replies: worker.replies,
            state: worker.state,
            generation: worker.generation,
        })
    }

    /// Recompute from the supplied inputs. This checks execution consistency
    /// only. A receipt is neither authenticated nor permission to run effects.
    pub fn replay(&self, receipt: &Report) -> Result<(), Error> {
        if receipt.revision != self.revision
            || receipt.handler != self.handler.id()
            || receipt.actions.len() > 2 * SEND_LIMIT as usize + 2
            || receipt.replies.len() > SEND_LIMIT as usize
        {
            return Err(Error::ReplayMismatch);
        }
        let observed = self.run(receipt.config, |worker| {
            for action in &receipt.actions {
                match *action {
                    Action::Send { sender, message } => {
                        let _ = worker.sender(sender).try_send(message);
                    }
                    Action::Step => {
                        worker.step();
                    }
                    Action::Close => worker.close(),
                    Action::Cancel => worker.cancel(),
                }
            }
        })?;
        if &observed == receipt {
            Ok(())
        } else {
            Err(Error::ReplayMismatch)
        }
    }
}
