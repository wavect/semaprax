//! One scoped evaluation thread shared by all requests in this run.
//! The in-flight envelope retains its queue slot until its result commits.
use super::{Action, Config, Error, Inbox, Reject, Reply, Report, Service, Worker, SEND_LIMIT};
use crate::interpreter::retained_call::MailboxEvaluator;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    inbox: Inbox,
    cancelled: bool,
    replies: Vec<Reply>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// A borrowed endpoint. Its replies and tickets belong to this run only.
pub struct Client<'a> {
    shared: &'a Shared,
    capacity: usize,
}

/// A handle to one accepted message. Dropping it does not cancel the message.
pub struct Pending<'a> {
    shared: &'a Shared,
    ticket: u32,
}

impl Pending<'_> {
    pub fn ticket(&self) -> u32 {
        self.ticket
    }

    /// Wait at most the remaining monotonic budget after each wakeup.
    /// A zero timeout polls. The result remains available for a later wait.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<Reply> {
        let start = Instant::now();
        let mut state = self.shared.state.lock().unwrap();
        loop {
            if let Some(reply) = state.replies.get(self.ticket as usize) {
                return Some(reply.clone());
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return None;
            }
            let interval = remaining.min(Duration::from_secs(86_400));
            state = self.shared.changed.wait_timeout(state, interval).unwrap().0;
        }
    }
}

impl Client<'_> {
    /// Attempt a send without blocking on capacity.
    pub fn try_send(&self, sender: u8, message: i64) -> Result<Pending<'_>, Reject> {
        let mut state = self.shared.state.lock().unwrap();
        if state.cancelled {
            return Err(Reject::Closed);
        }
        let ticket = state.inbox.submit(sender, message, self.capacity)?;
        self.shared.changed.notify_all();
        Ok(Pending {
            shared: self.shared,
            ticket,
        })
    }

    /// Accept a consecutive set of tickets or reject the batch untouched.
    pub fn try_send_batch(&self, sender: u8, messages: &[i64]) -> Result<Vec<Pending<'_>>, Reject> {
        let mut state = self.shared.state.lock().unwrap();
        if state.cancelled || state.inbox.closed {
            return Err(Reject::Closed);
        }
        let inbox = &mut state.inbox;
        if messages.len() > (SEND_LIMIT - inbox.next) as usize {
            return Err(Reject::Limit);
        }
        if messages.len() > self.capacity - inbox.pending.len() {
            return Err(Reject::Full);
        }
        let mut tickets = Vec::with_capacity(messages.len());
        for &message in messages {
            let ticket = inbox
                .submit(sender, message, self.capacity)
                .expect("validated batch owns all reserved slots");
            tickets.push(Pending {
                shared: self.shared,
                ticket,
            });
        }
        self.shared.changed.notify_all();
        Ok(tickets)
    }

    /// Refuse new messages and drain those already accepted.
    pub fn close(&self) {
        let mut state = self.shared.state.lock().unwrap();
        if !state.cancelled && !state.inbox.closed {
            state.inbox.closed = true;
            state.inbox.actions.push(Action::Close);
            self.shared.changed.notify_all();
        }
    }

    /// Refuse sends immediately. A handler already running settles first.
    pub fn cancel(&self) {
        self.shared.state.lock().unwrap().cancelled = true;
        self.shared.changed.notify_all();
    }
}

impl Drop for Client<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.cancel();
        } else {
            self.close();
        }
    }
}

impl Service<'_> {
    /// Start a scoped evaluator and handle messages until close, cancellation
    /// or stop. On client unwind settle pending work and resume its panic.
    pub fn serve(&self, config: Config, body: impl FnOnce(&Client<'_>)) -> Result<Report, Error> {
        let mut failed_start = false;
        let report = self.run(config, |worker| {
            let shared = Shared::default();
            std::thread::scope(|scope| {
                let client = Client {
                    shared: &shared,
                    capacity: config.capacity,
                };
                let Ok(handle) =
                    MailboxEvaluator::spawn(scope, |evaluator| pump(worker, &shared, evaluator))
                else {
                    failed_start = true;
                    return;
                };
                body(&client);
                drop(client);
                if let Err(payload) = handle.join() {
                    std::panic::resume_unwind(payload);
                }
            });
        })?;
        if failed_start {
            Err(Error::WorkerStart)
        } else {
            Ok(report)
        }
    }
}

fn pump(worker: &mut Worker<'_>, shared: &Shared, evaluator: &MailboxEvaluator) {
    let mut state = shared.state.lock().unwrap();
    loop {
        if state.cancelled {
            std::mem::swap(worker.inbox(), &mut state.inbox);
            worker.cancel();
            publish(worker, &mut state, shared);
            return;
        }
        let Some(item) = state.inbox.pending.front() else {
            if state.inbox.closed {
                std::mem::swap(worker.inbox(), &mut state.inbox);
                state.inbox.closed = true;
                return;
            }
            state = shared.changed.wait(state).unwrap();
            continue;
        };
        let message = item.message;
        drop(state);
        let candidate = worker.handler.apply_on(
            Some(evaluator),
            worker.state,
            message,
            worker.config.max_steps,
        );
        state = shared.state.lock().unwrap();
        // Keep the head in the queue while evaluating. Sends racing with
        // evaluation precede Step in the replay trace, including on Stop.
        std::mem::swap(worker.inbox(), &mut state.inbox);
        worker.inbox().actions.push(Action::Step);
        let item = worker
            .inbox()
            .pending
            .pop_front()
            .expect("only this loop removes the head");
        worker.settle(item, candidate);
        publish(worker, &mut state, shared);
        std::mem::swap(worker.inbox(), &mut state.inbox);
    }
}

fn publish(worker: &Worker<'_>, state: &mut State, shared: &Shared) {
    state
        .replies
        .extend_from_slice(&worker.replies[state.replies.len()..]);
    shared.changed.notify_all();
}
