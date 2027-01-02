//! One acceptor, fixed scoped workers and one thread-confined state owner.
use super::{exchange_response, read_exchange, render, HttpExchange, PendingResponse};
use crate::reference_service::mapping::{self, BoundHost, CommittedState};
use semaprax::network_provider::{
    DeadlinePolicy, NetworkFailure, NetworkProvider, PeerInterrupt, PendingPeer, ProviderListener,
    TcpNetworkProvider, WaitState,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TrySendError},
    Arc, Mutex, Weak,
};
use std::thread;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(2);
const MAX_RESPONSE: usize = 256 * 1024;

/// Operator limits. Queue entries contain sockets, never buffered bodies.
#[derive(Clone, Copy, Debug)]
pub struct PoolLimits {
    workers: usize,
    queue: usize,
    request: Duration,
    drain: Duration,
}

impl PoolLimits {
    /// Up to 16 workers, 64 queued peers and 30 seconds per deadline.
    pub fn new(workers: usize, queue: usize, request_ms: u64, drain_ms: u64) -> Option<Self> {
        ((1..=16).contains(&workers)
            && (1..=64).contains(&queue)
            && (1..=30000).contains(&request_ms)
            && (1..=30000).contains(&drain_ms))
        .then_some(Self {
            workers,
            queue,
            request: Duration::from_millis(request_ms),
            drain: Duration::from_millis(drain_ms),
        })
    }
}

/// A pool-level failure. Peer errors never terminate the listener.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PoolError {
    Startup,
    Listener,
    Worker,
}

struct Request {
    deadline: Instant,
    drain: Duration,
    cancelled: AtomicBool,
    socket: PeerInterrupt,
    delivery: Mutex<Option<PeerInterrupt>>,
}

impl Request {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.socket.interrupt();
        if let Some(active) = self.delivery.lock().expect("delivery socket").take() {
            active.interrupt();
        }
    }
}

/// Each request has a unique shared identity and a private reply channel.
/// Neither grants access to other peers, to the listener or to the store.
#[derive(Clone)]
pub(in crate::reference_service) struct RequestBudget(Arc<Request>);

impl RequestBudget {
    pub(in crate::reference_service) fn expired(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire) || Instant::now() >= self.0.deadline
    }

    pub(in crate::reference_service) fn track_delivery(&self, socket: PeerInterrupt) -> bool {
        let mut active = self.0.delivery.lock().expect("delivery socket");
        if self.expired() {
            return false;
        }
        *active = Some(socket);
        true
    }

    pub(in crate::reference_service) fn delivery_budget(&self) -> Option<Duration> {
        if self.expired() {
            return None;
        }
        self.0.deadline.checked_duration_since(Instant::now())
    }

    pub(in crate::reference_service) fn connection_budget(&self) -> Option<Duration> {
        // No socket interrupt exists during resolution and connection setup.
        // Cap that phase even if the request timeout is much longer.
        self.delivery_budget().map(|left| left.min(self.0.drain))
    }
}

struct Job {
    peer: PendingPeer,
    budget: RequestBudget,
}

pub(in crate::reference_service) struct Command {
    pub(in crate::reference_service) exchange: HttpExchange,
    pub(in crate::reference_service) budget: RequestBudget,
    pub(in crate::reference_service) reply: SyncSender<PendingResponse>,
}

fn expired() -> PendingResponse {
    PendingResponse {
        status: 503,
        body: r#"{"error":"request_expired"}"#.into(),
    }
}

/// Serve one explicitly bound loopback listener. Its TLS policy follows each
/// peer into the pool. Signal `stop` to close admission and drain. Returning
/// from this function joins all workers, including on partial startup.
pub fn serve_bounded(
    provider: TcpNetworkProvider,
    listener: ProviderListener,
    limits: PoolLimits,
    stop: &AtomicBool,
    host: &mut BoundHost<'_, '_>,
    committed: &mut CommittedState,
    ready: impl FnOnce(),
) -> Result<(), PoolError> {
    let admission = mapping::Admission::new(host, committed);
    let checks = &admission;
    let (submit, commands) = mpsc::sync_channel::<Command>(limits.workers);
    let handle = move |exchange: HttpExchange, budget: RequestBudget| {
        if let Some(response) = checks.check(&exchange) {
            return response;
        }
        let (reply, result) = mpsc::sync_channel(1);
        // No worker may block sending to the owner during shutdown.
        if budget.expired()
            || submit
                .try_send(Command {
                    exchange,
                    budget: budget.clone(),
                    reply,
                })
                .is_err()
        {
            return expired();
        }
        while !budget.expired() {
            match result.recv_timeout(POLL) {
                Ok(response) => return response,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        expired()
    };
    let owner = || mapping::own(&admission, host, committed, commands);
    run(provider, listener, limits, stop, ready, handle, owner)
}

fn run(
    provider: TcpNetworkProvider,
    listener: ProviderListener,
    limits: PoolLimits,
    stop: &AtomicBool,
    ready: impl FnOnce(),
    handle: impl Fn(HttpExchange, RequestBudget) -> PendingResponse + Sync + Send,
    owner: impl FnOnce(),
) -> Result<(), PoolError> {
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let failed = AtomicBool::new(false);
    thread::scope(|scope| {
        let (send, receive) = mpsc::sync_channel(limits.queue);
        let work = Arc::new(Mutex::new(receive));
        let handle = Arc::new(handle);
        let mut workers = Vec::new();
        for n in 0..limits.workers {
            let jobs = Arc::clone(&work);
            let dispatch = Arc::clone(&handle);
            let failure = &failed;
            let worker = thread::Builder::new()
                .name(format!("reference-peer-{n}"))
                .spawn_scoped(scope, move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        worker(&jobs, &*dispatch)
                    }));
                    if result.is_err() {
                        failure.store(true, Ordering::Release);
                    }
                })
                .map_err(|_| PoolError::Startup)?;
            workers.push(worker);
        }
        drop(work);
        drop(handle);
        let (start, started) = mpsc::sync_channel(0);
        let failure = &failed;
        let acceptor = thread::Builder::new()
            .name("reference-listener".into())
            .spawn_scoped(scope, move || {
                started.recv().map_err(|_| PoolError::Startup)?;
                accept(provider, listener, limits, stop, failure, send)
            })
            .map_err(|_| PoolError::Startup)?;
        if !stop.load(Ordering::Acquire) {
            ready();
        }
        start.send(()).map_err(|_| PoolError::Startup)?;
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(owner)).is_err() {
            failed.store(true, Ordering::Release);
        }
        let result = acceptor.join().map_err(|_| PoolError::Worker)?;
        for worker in workers {
            worker.join().map_err(|_| PoolError::Worker)?;
        }
        if failed.load(Ordering::Acquire) {
            Err(PoolError::Worker)
        } else {
            result
        }
    })
}

fn accept(
    mut provider: TcpNetworkProvider,
    listener: ProviderListener,
    limits: PoolLimits,
    stop: &AtomicBool,
    failed: &AtomicBool,
    send: SyncSender<Job>,
) -> Result<(), PoolError> {
    let mut live: Vec<Weak<Request>> = Vec::with_capacity(limits.queue + limits.workers);
    let policy = DeadlinePolicy::new(limits.request);
    let mut result = Ok(());
    while !stop.load(Ordering::Acquire) && !failed.load(Ordering::Acquire) {
        // Keep only cancellation rights, never the open socket itself.
        live.retain(|entry| {
            if let Some(request) = entry.upgrade() {
                if Instant::now() >= request.deadline {
                    request.cancel();
                    return false;
                }
                true
            } else {
                false
            }
        });
        match provider.wait_listener(listener, POLL.as_millis() as u32) {
            Ok(WaitState::Timeout) => continue,
            Ok(WaitState::Readable) => {}
            Err(NetworkFailure::TransferFailed) => {
                thread::sleep(POLL);
                continue;
            }
            _ => {
                result = Err(PoolError::Listener);
                break;
            }
        }
        if stop.load(Ordering::Acquire) || failed.load(Ordering::Acquire) {
            break;
        }
        let deadline = Instant::now() + limits.request;
        let (peer, socket) = match provider.take_waiting_peer(listener, &policy) {
            Ok(pair) => pair,
            Err(NetworkFailure::AcceptFailed) => {
                thread::sleep(POLL);
                continue;
            }
            Err(_) => {
                result = Err(PoolError::Listener);
                break;
            }
        };
        let request = Arc::new(Request {
            deadline,
            drain: limits.drain,
            cancelled: AtomicBool::new(false),
            socket,
            delivery: Mutex::new(None),
        });
        let ticket = Arc::downgrade(&request);
        let job = Job {
            peer,
            budget: RequestBudget(request),
        };
        match send.try_send(job) {
            Ok(()) => live.push(ticket),
            // Refuse before TLS, parsing, grants or application work. Writing
            // an HTTP response here would block the acceptor or downgrade TLS.
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => {
                result = Err(PoolError::Worker);
                break;
            }
        }
    }
    let until = Instant::now() + limits.drain;
    let _ = provider.close_listener(listener);
    drop(send);
    while !live.is_empty() {
        let now = Instant::now();
        live.retain(|peer| {
            let Some(request) = peer.upgrade() else {
                return false;
            };
            if now >= until || now >= request.deadline || failed.load(Ordering::Acquire) {
                request.cancel();
                return false;
            }
            true
        });
        if !live.is_empty() {
            thread::sleep(POLL);
        }
    }
    result
}

fn worker(
    jobs: &Mutex<Receiver<Job>>,
    dispatch: &impl Fn(HttpExchange, RequestBudget) -> PendingResponse,
) {
    let mut provider = TcpNetworkProvider::new();
    loop {
        // Drop the receive lock before touching any client.
        let next = jobs.lock().expect("queue").recv();
        let Ok(Job { peer, budget }) = next else {
            break;
        };
        if budget.expired() {
            continue;
        }
        let Ok(connection) = peer.open(&mut provider) else {
            continue;
        };
        let request = read_exchange(&mut provider, connection);
        if !budget.expired() {
            let response =
                exchange_response(request, |exchange| dispatch(exchange, budget.clone()));
            if !budget.expired() && response.body.len() <= MAX_RESPONSE {
                let _ = provider.send(connection, &render(&response));
            }
        }
        let _ = provider.close(connection);
        provider.settle();
    }
}

#[cfg(test)]
mod tests;
