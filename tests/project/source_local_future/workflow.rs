//! Adversarial runtime tests for the bounded workflow chain (#4148).
//!
//! Every Future is polled by hand with a counting waker, so a missing wake is a
//! failed assertion rather than something an executor can hide. The generated
//! SDK route and compile-time rejections have their own gate.

use super::*;
use semaprax::project::ProjectRevision;
use semaprax::resumable_effects::source_local_future::workflow::{workflow, Failure, Grant, Stop};
use semaprax::resumable_effects::source_local_future::SourceLocalFutureFailure;
use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::task::Wake;

const GENERATION: u64 = 7;
const SEED: i64 = 41;
const FUEL: usize = 10_000;
/// Requests made by `ask` from `SEED` when the host answers `request + 1`.
const REQUESTS: [i64; 3] = [42, 85, 171];
/// Source result after each of those stages.
const RESULTS: [i64; 3] = [84, 170, 342];
const DEADLINE: Duration = Duration::from_secs(20);

/// Deliberately neither `Clone` nor `Copy`: the workflow must move it out.
#[derive(Debug, PartialEq)]
struct HostError(u32);

/// A comparable projection, so the tests need no traits on `Failure` itself.
#[derive(Debug, PartialEq)]
enum Seen {
    Pending,
    Done(i64),
    Host(HostError),
    Source(SourceLocalFutureFailure),
    Revoked,
    Cancelled,
    TimedOut,
    Panicked,
    Settled,
}

fn poll<F>(flow: &mut Pin<Box<F>>, waker: &Waker) -> Seen
where
    F: Future<Output = Result<i64, Failure<HostError>>> + ?Sized,
{
    match flow.as_mut().poll(&mut Context::from_waker(waker)) {
        Poll::Pending => Seen::Pending,
        Poll::Ready(Ok(value)) => Seen::Done(value),
        Poll::Ready(Err(Failure::Host(error))) => Seen::Host(error),
        Poll::Ready(Err(Failure::Source(error))) => Seen::Source(error),
        Poll::Ready(Err(Failure::Revoked)) => Seen::Revoked,
        Poll::Ready(Err(Failure::Cancelled)) => Seen::Cancelled,
        Poll::Ready(Err(Failure::TimedOut)) => Seen::TimedOut,
        Poll::Ready(Err(Failure::Panicked)) => Seen::Panicked,
        Poll::Ready(Err(Failure::Settled)) => Seen::Settled,
    }
}

struct CountingWake(AtomicUsize);

impl Wake for CountingWake {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct Probe(Arc<CountingWake>);

impl Probe {
    fn new() -> Self {
        Self(Arc::new(CountingWake(AtomicUsize::new(0))))
    }

    fn waker(&self) -> Waker {
        Waker::from(Arc::clone(&self.0))
    }

    fn count(&self) -> usize {
        self.0 .0.load(Ordering::SeqCst)
    }

    /// Poll as an executor would: again only after a wake. A workflow may
    /// either self-wake between stages or advance within one poll.
    fn settle<F>(&self, flow: &mut Pin<Box<F>>) -> Seen
    where
        F: Future<Output = Result<i64, Failure<HostError>>> + ?Sized,
    {
        for _ in 0..128 {
            let before = self.count();
            let seen = poll(flow, &self.waker());
            if seen != Seen::Pending || self.count() == before {
                return seen;
            }
        }
        panic!("workflow keeps waking itself without progress");
    }
}

enum Answer {
    Value(i64),
    Fail(u32),
    Panic,
}

#[derive(Default)]
struct HostState {
    requests: Vec<i64>,
    answers: VecDeque<Answer>,
    waker: Option<Waker>,
    live: usize,
    panic_on_request: Option<usize>,
}

#[derive(Clone, Default)]
struct Host(Arc<Mutex<HostState>>);

impl Host {
    fn handler(&self) -> impl FnMut(i64) -> Reply + Send + 'static {
        let host = self.clone();
        move |request| {
            let panics = {
                let mut state = host.0.lock().unwrap();
                state.requests.push(request);
                state.panic_on_request == Some(state.requests.len())
            };
            assert!(!panics, "scripted handler panic");
            host.0.lock().unwrap().live += 1;
            Reply(host.clone())
        }
    }

    fn requests(&self) -> Vec<i64> {
        self.0.lock().unwrap().requests.clone()
    }

    fn live(&self) -> usize {
        self.0.lock().unwrap().live
    }

    fn waker(&self) -> Waker {
        let waker = self.0.lock().unwrap().waker.clone();
        waker.expect("pending host Future registered a waker")
    }

    fn queue(&self, answer: Answer) {
        self.0.lock().unwrap().answers.push_back(answer);
    }

    fn answer(&self, answer: Answer) {
        self.queue(answer);
        let waker = self.0.lock().unwrap().waker.take();
        waker
            .expect("pending host Future registered a waker")
            .wake();
    }

    fn next_value(&self) -> Answer {
        Answer::Value(self.requests().last().unwrap() + 1)
    }
}

struct Reply(Host);

impl Future for Reply {
    type Output = Result<i64, HostError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let answer = {
            let mut state = self.0 .0.lock().unwrap();
            let answer = state.answers.pop_front();
            if answer.is_none() {
                state.waker = Some(context.waker().clone());
            }
            answer
        };
        match answer {
            None => Poll::Pending,
            Some(Answer::Value(value)) => Poll::Ready(Ok(value)),
            Some(Answer::Fail(code)) => Poll::Ready(Err(HostError(code))),
            Some(Answer::Panic) => panic!("scripted host Future panic"),
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.0 .0.lock().unwrap().live -= 1;
    }
}

#[derive(Default)]
struct StopState {
    signal: Option<Stop>,
    waker: Option<Waker>,
}

#[derive(Clone, Default)]
struct StopSwitch(Arc<Mutex<StopState>>);

impl StopSwitch {
    fn fire(&self, signal: Stop) {
        let waker = {
            let mut state = self.0.lock().unwrap();
            state.signal = Some(signal);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl Future for StopSwitch {
    type Output = Stop;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Stop> {
        let mut state = self.0.lock().unwrap();
        match state.signal.take() {
            Some(signal) => Poll::Ready(signal),
            None => {
                state.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

type Flow = Pin<Box<dyn Future<Output = Result<i64, Failure<HostError>>>>>;

struct Rig {
    flow: Flow,
    host: Host,
    stop: StopSwitch,
    probe: Probe,
}

impl Rig {
    fn new(revision: &Arc<ProjectRevision>, grant: &Grant, stages: u8) -> Self {
        let host = Host::default();
        let stop = StopSwitch::default();
        let flow = workflow(
            Arc::clone(revision),
            grant.clone(),
            GENERATION,
            SEED,
            stages,
            FUEL,
            host.handler(),
            stop.clone(),
        )
        .unwrap();
        assert!(host.requests().is_empty(), "construction called the host");
        Self {
            flow: Box::pin(flow),
            host,
            stop,
            probe: Probe::new(),
        }
    }

    fn settle(&mut self) -> Seen {
        self.probe.settle(&mut self.flow)
    }

    /// Suspend inside the one-based `stage`, answering every earlier stage.
    fn pause_at(&mut self, stage: usize) {
        assert_eq!(self.settle(), Seen::Pending);
        for _ in 1..stage {
            self.answer_next();
            assert_eq!(self.settle(), Seen::Pending);
        }
        assert_eq!(self.host.requests(), REQUESTS[..stage]);
        assert_eq!(self.host.live(), 1);
    }

    /// Answer the pending request and require that the caller was woken.
    fn answer_next(&self) {
        let before = self.probe.count();
        self.host.answer(self.host.next_value());
        assert!(self.probe.count() > before, "host completion was missed");
    }

    /// A settled workflow holds no host Future and never restarts work.
    fn assert_settled(&mut self) {
        let requests = self.host.requests();
        assert_eq!(self.host.live(), 0, "settlement kept a host Future");
        for _ in 0..2 {
            assert_eq!(self.settle(), Seen::Settled);
        }
        assert_eq!(self.host.requests(), requests);
    }

    /// Drop the workflow and require release of every captured resource,
    /// including any waker the still-live grant could have retained.
    fn release(self) {
        let Self {
            flow,
            host,
            stop,
            probe,
        } = self;
        drop(flow);
        assert_eq!(host.live(), 0, "host Future leaked");
        assert_eq!(Arc::strong_count(&host.0), 1, "handler leaked");
        assert_eq!(Arc::strong_count(&stop.0), 1, "stop Future leaked");
        // These are the fixture's own wakers, not the workflow's.
        host.0.lock().unwrap().waker = None;
        stop.0.lock().unwrap().waker = None;
        assert_eq!(Arc::strong_count(&probe.0), 1, "waker leaked");
    }
}

fn authenticated_revision() -> Arc<ProjectRevision> {
    let fixture = Fixture::new();
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        snapshot.check()?;
        Ok(snapshot.retain_revision())
    })
    .unwrap()
}

fn grant() -> Grant {
    Grant::new(GENERATION).unwrap()
}

/// Turn a self-deadlock into a failure. A panic in `body` also fails here.
fn within_deadline(body: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        body();
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(DEADLINE)
        .expect("workflow deadlocked or its thread panicked");
    worker.join().unwrap();
}

#[test]
fn invalid_limits_and_stale_grants_refuse_before_any_host_call() {
    assert!(Grant::new(0).is_none());
    assert_eq!(grant().generation(), GENERATION);

    let revision = authenticated_revision();
    let refuse = |grant: Grant, generation: u64, stages: u8, fuel: usize| {
        let host = Host::default();
        let refusal = workflow(
            Arc::clone(&revision),
            grant,
            generation,
            SEED,
            stages,
            fuel,
            host.handler(),
            StopSwitch::default(),
        )
        .err()
        .expect("invalid workflow was constructed");
        assert_eq!(refusal[0].code, "SPX-H006");
        assert!(host.requests().is_empty());
        assert_eq!(Arc::strong_count(&host.0), 1);
    };
    for stages in [0, 33, u8::MAX] {
        refuse(grant(), GENERATION, stages, FUEL);
    }
    for fuel in [0, usize::MAX] {
        refuse(grant(), GENERATION, 1, fuel);
    }
    for generation in [0, GENERATION - 1, GENERATION + 1] {
        refuse(grant(), generation, 1, FUEL);
    }
    let revoked = grant();
    revoked.clone().revoke();
    refuse(revoked, GENERATION, 1, FUEL);
    assert_eq!(Arc::strong_count(&revision), 1);
}

#[test]
fn each_stage_feeds_the_next_and_calls_the_host_exactly_once() {
    let revision = authenticated_revision();
    let grant = grant();
    for stages in 1..=3 {
        let mut rig = Rig::new(&revision, &grant, stages as u8);
        rig.pause_at(stages);
        for _ in 0..3 {
            assert_eq!(rig.settle(), Seen::Pending);
        }
        assert_eq!(rig.host.requests(), REQUESTS[..stages]);
        rig.answer_next();
        assert_eq!(rig.settle(), Seen::Done(RESULTS[stages - 1]));
        rig.assert_settled();
        // Settlement is sticky: a later revocation cannot replace it.
        if stages == 3 {
            grant.revoke();
            rig.assert_settled();
        }
        rig.release();
    }
    assert_eq!(Arc::strong_count(&revision), 1);
}

#[test]
fn ready_host_reaches_the_stage_limit_with_fuel_renewed_per_stage() {
    let revision = authenticated_revision();
    let run = |stages: u8, fuel: usize| {
        // A local-only capture stays admissible for a local workflow.
        let calls = Rc::new(Cell::new(0));
        let seen = Rc::clone(&calls);
        let flow = workflow(
            Arc::clone(&revision),
            grant(),
            GENERATION,
            0,
            stages,
            fuel,
            move |request| {
                seen.set(seen.get() + 1);
                std::future::ready(Ok::<i64, HostError>(request + 1))
            },
            std::future::pending::<Stop>(),
        )
        .ok()?;
        let result = Probe::new().settle(&mut Box::pin(flow));
        Some((result, calls.get()))
    };

    // The least fuel that completes one stage must complete all 32. A budget
    // shared by the chain would be exhausted by the second stage.
    let least = (1..=FUEL)
        .find(|fuel| match run(1, *fuel) {
            None => false,
            Some((Seen::Source(SourceLocalFutureFailure::FuelExhausted), _)) => false,
            Some(outcome) => {
                assert_eq!(outcome, (Seen::Done(2), 1));
                true
            }
        })
        .expect("one stage completes within the ordinary fuel");
    let expected = (0..32).fold(0i64, |seed, _| 2 * seed + 2);
    assert_eq!(run(32, least), Some((Seen::Done(expected), 32)));
}

#[test]
fn stop_wins_over_a_ready_host_at_every_stage() {
    let revision = authenticated_revision();
    let grant = grant();
    for stage in 1..=3 {
        for timed_out in [false, true] {
            for host_ready in [false, true] {
                let mut rig = Rig::new(&revision, &grant, 3);
                rig.pause_at(stage);
                if host_ready {
                    rig.answer_next();
                }
                let before = rig.probe.count();
                let (signal, expected) = if timed_out {
                    (Stop::TimedOut, Seen::TimedOut)
                } else {
                    (Stop::Cancelled, Seen::Cancelled)
                };
                rig.stop.fire(signal);
                assert!(rig.probe.count() > before, "stop signal was missed");
                assert_eq!(rig.settle(), expected);
                assert_eq!(rig.host.requests(), REQUESTS[..stage]);
                rig.assert_settled();
                rig.release();
            }
        }
    }
    assert_eq!(Arc::strong_count(&revision), 1);
}

#[test]
fn drop_before_polling_or_at_any_stage_releases_everything() {
    let revision = authenticated_revision();
    let grant = grant();
    Rig::new(&revision, &grant, 3).release();
    for stage in 1..=3 {
        let mut rig = Rig::new(&revision, &grant, 3);
        rig.pause_at(stage);
        let late = rig.host.waker();
        let host = Arc::downgrade(&rig.host.0);
        drop(rig);
        assert!(host.upgrade().is_none(), "dropped workflow kept its host");
        late.wake_by_ref();
        late.wake();
    }
    assert_eq!(Arc::strong_count(&revision), 1);
    grant.revoke();
}

#[test]
fn revocation_wakes_every_pending_call_and_blocks_its_continuation() {
    let revision = authenticated_revision();
    let shared = grant();
    let mut pending = Vec::new();
    for stage in 1..=3 {
        for host_ready in [false, true] {
            let mut rig = Rig::new(&revision, &shared.clone(), 3);
            rig.pause_at(stage);
            if host_ready {
                rig.answer_next();
            }
            pending.push((stage, rig));
        }
    }
    let mut unpolled = Rig::new(&revision, &shared, 3);
    let mut dropped = Rig::new(&revision, &shared, 3);
    dropped.pause_at(1);
    let Rig {
        flow,
        probe: dropped_probe,
        ..
    } = dropped;
    drop(flow);
    // An equal generation number is not the same grant.
    let other_grant = grant();
    let mut other = Rig::new(&revision, &other_grant, 1);
    other.pause_at(1);

    let before: Vec<_> = pending.iter().map(|(_, rig)| rig.probe.count()).collect();
    let (dropped_before, other_before) = (dropped_probe.count(), other.probe.count());
    shared.revoke();
    shared.revoke();
    for ((stage, rig), before) in pending.iter().zip(before) {
        assert!(rig.probe.count() > before, "stage {stage} was not woken");
    }
    assert_eq!(dropped_probe.count(), dropped_before);
    assert_eq!(other.probe.count(), other_before);

    for (stage, mut rig) in pending {
        assert_eq!(rig.settle(), Seen::Revoked);
        assert_eq!(rig.host.requests(), REQUESTS[..stage]);
        rig.assert_settled();
        rig.release();
    }
    assert_eq!(unpolled.settle(), Seen::Revoked);
    assert!(unpolled.host.requests().is_empty());
    unpolled.assert_settled();
    unpolled.release();

    other.answer_next();
    assert_eq!(other.settle(), Seen::Done(RESULTS[0]));
    other.release();
    assert_eq!(Arc::strong_count(&revision), 1);
}

#[test]
fn replacement_waker_owns_host_stop_and_revocation_wakes() {
    let revision = authenticated_revision();
    for trigger in 0..3 {
        let grant = grant();
        let mut rig = Rig::new(&revision, &grant, 2);
        rig.pause_at(2);
        let old = std::mem::replace(&mut rig.probe, Probe::new());
        assert_eq!(rig.settle(), Seen::Pending);
        assert_eq!(Arc::strong_count(&old.0), 1, "replaced waker was retained");
        let (old_count, new_count) = (old.count(), rig.probe.count());
        let expected = match trigger {
            0 => {
                rig.answer_next();
                Seen::Done(RESULTS[1])
            }
            1 => {
                rig.stop.fire(Stop::Cancelled);
                Seen::Cancelled
            }
            _ => {
                grant.revoke();
                Seen::Revoked
            }
        };
        assert_eq!(old.count(), old_count, "a replaced waker was woken");
        assert!(
            rig.probe.count() > new_count,
            "the current waker was missed"
        );
        assert_eq!(rig.settle(), expected);
        assert_eq!(rig.host.requests(), REQUESTS[..2]);
        rig.release();
    }
}

#[test]
fn repeated_and_late_wakes_never_duplicate_work() {
    let revision = authenticated_revision();
    let grant = grant();
    let mut rig = Rig::new(&revision, &grant, 2);
    rig.pause_at(1);
    let first_stage = rig.host.waker();
    for _ in 0..3 {
        first_stage.wake_by_ref();
        assert_eq!(rig.settle(), Seen::Pending);
    }
    assert_eq!(rig.host.requests(), REQUESTS[..1]);

    rig.answer_next();
    assert_eq!(rig.settle(), Seen::Pending);
    let second_stage = rig.host.waker();
    // The first stage is finished; its stale waker may only cause a poll.
    for _ in 0..3 {
        first_stage.wake_by_ref();
        assert_eq!(rig.settle(), Seen::Pending);
    }
    assert_eq!(rig.host.requests(), REQUESTS[..2]);
    assert_eq!(rig.host.live(), 1);

    rig.answer_next();
    assert_eq!(rig.settle(), Seen::Done(RESULTS[1]));
    for waker in [&first_stage, &second_stage] {
        waker.wake_by_ref();
        waker.wake_by_ref();
        rig.assert_settled();
    }
    drop((first_stage, second_stage));
    rig.release();
}

#[test]
fn typed_host_failure_and_panics_settle_at_their_stage() {
    let revision = authenticated_revision();
    let grant = grant();
    for stage in 1..=3 {
        let mut failing = Rig::new(&revision, &grant, 3);
        failing.pause_at(stage);
        failing.host.answer(Answer::Fail(stage as u32));
        assert_eq!(failing.settle(), Seen::Host(HostError(stage as u32)));
        assert_eq!(failing.host.requests(), REQUESTS[..stage]);
        failing.assert_settled();
        failing.release();

        let mut polling = Rig::new(&revision, &grant, 3);
        polling.pause_at(stage);
        polling.host.answer(Answer::Panic);
        assert_eq!(polling.settle(), Seen::Panicked);
        assert_eq!(polling.host.requests(), REQUESTS[..stage]);
        polling.assert_settled();
        polling.release();

        let mut creating = Rig::new(&revision, &grant, 3);
        creating.host.0.lock().unwrap().panic_on_request = Some(stage);
        if stage > 1 {
            creating.pause_at(stage - 1);
            creating.answer_next();
        }
        assert_eq!(creating.settle(), Seen::Panicked);
        assert_eq!(creating.host.requests(), REQUESTS[..stage]);
        creating.assert_settled();
        creating.release();
    }
    assert_eq!(Arc::strong_count(&revision), 1);
}

#[test]
fn checked_source_failure_stops_the_chain() {
    let revision = authenticated_revision();
    let grant = grant();

    // `answer + seed` overflows while resuming the first stage.
    let mut continuation = Rig::new(&revision, &grant, 3);
    continuation.pause_at(1);
    continuation.host.answer(Answer::Value(i64::MAX));
    let seen = continuation.settle();
    assert!(
        matches!(
            seen,
            Seen::Source(SourceLocalFutureFailure::LanguageFailure(_))
        ),
        "{seen:?}"
    );
    assert_eq!(continuation.host.requests(), REQUESTS[..1]);
    continuation.assert_settled();
    continuation.release();

    // The first stage yields i64::MAX, so the second prefix overflows before
    // it can make a request.
    let mut prefix = Rig::new(&revision, &grant, 3);
    prefix.pause_at(1);
    prefix.host.answer(Answer::Value(i64::MAX - SEED));
    let seen = prefix.settle();
    assert!(matches!(seen, Seen::Source(_)), "{seen:?}");
    assert_eq!(prefix.host.requests(), REQUESTS[..1]);
    prefix.assert_settled();
    prefix.release();
}

#[test]
fn host_may_revoke_its_own_grant_without_deadlock_or_continuation() {
    let revision = authenticated_revision();
    within_deadline(move || {
        for stages in [1, 3] {
            for during_creation in [true, false] {
                let grant = grant();
                let revoker = grant.clone();
                let calls = Arc::new(AtomicUsize::new(0));
                let counted = Arc::clone(&calls);
                let flow = workflow(
                    Arc::clone(&revision),
                    grant,
                    GENERATION,
                    SEED,
                    stages,
                    FUEL,
                    move |request| {
                        counted.fetch_add(1, Ordering::SeqCst);
                        if during_creation {
                            revoker.revoke();
                        }
                        let revoker = revoker.clone();
                        async move {
                            if !during_creation {
                                revoker.revoke();
                            }
                            Ok::<i64, HostError>(request + 1)
                        }
                    },
                    std::future::pending::<Stop>(),
                )
                .unwrap();
                let mut flow = Box::pin(flow);
                let probe = Probe::new();
                assert_eq!(probe.settle(&mut flow), Seen::Revoked);
                assert_eq!(probe.settle(&mut flow), Seen::Settled);
                assert_eq!(calls.load(Ordering::SeqCst), 1);
            }
        }
    });
}

struct ReentrantWake {
    grant: Mutex<Option<Grant>>,
    wakes: AtomicUsize,
}

impl Wake for ReentrantWake {
    fn wake(self: Arc<Self>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        let grant = self.grant.lock().unwrap().take();
        if let Some(grant) = grant {
            grant.revoke();
        }
    }
}

#[test]
fn revocation_runs_wakers_without_holding_the_grant_lock() {
    let revision = authenticated_revision();
    within_deadline(move || {
        let grant = grant();
        let mut rig = Rig::new(&revision, &grant, 1);
        let wake = Arc::new(ReentrantWake {
            grant: Mutex::new(None),
            wakes: AtomicUsize::new(0),
        });
        let waker = Waker::from(Arc::clone(&wake));
        for _ in 0..3 {
            assert_eq!(poll(&mut rig.flow, &waker), Seen::Pending);
        }
        *wake.grant.lock().unwrap() = Some(grant.clone());
        let before = wake.wakes.load(Ordering::SeqCst);
        grant.revoke();
        assert!(wake.wakes.load(Ordering::SeqCst) > before);
        assert_eq!(poll(&mut rig.flow, &waker), Seen::Revoked);
    });
}

struct ChannelWake(mpsc::Sender<()>);

impl Wake for ChannelWake {
    fn wake(self: Arc<Self>) {
        // A late wake may arrive after the polling thread has finished.
        let _ = self.0.send(());
    }
}

#[test]
fn sendable_workflow_migrates_threads_and_receives_remote_wakes() {
    fn assert_send<T: Send>(_: &T) {}

    let revision = authenticated_revision();
    for revoke in [false, true] {
        let grant = grant();
        let host = Host::default();
        let flow = workflow(
            Arc::clone(&revision),
            grant.clone(),
            GENERATION,
            SEED,
            2,
            FUEL,
            host.handler(),
            StopSwitch::default(),
        )
        .unwrap();
        assert_send(&flow);
        let mut flow = Box::pin(flow);
        let origin = Probe::new();
        assert_eq!(origin.settle(&mut flow), Seen::Pending);
        let origin_count = origin.count();

        let (suspended, ready) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let (sender, wakes) = mpsc::channel();
            let waker = Waker::from(Arc::new(ChannelWake(sender)));
            let mut seen = poll(&mut flow, &waker);
            assert_eq!(seen, Seen::Pending);
            suspended.send(()).unwrap();
            while seen == Seen::Pending {
                wakes.recv_timeout(DEADLINE).expect("remote wake was lost");
                seen = poll(&mut flow, &waker);
            }
            seen
        });
        ready.recv_timeout(DEADLINE).unwrap();
        let (expected, requests) = if revoke {
            grant.revoke();
            (Seen::Revoked, 1)
        } else {
            host.queue(Answer::Value(REQUESTS[0] + 1));
            host.answer(Answer::Value(REQUESTS[1] + 1));
            (Seen::Done(RESULTS[1]), 2)
        };
        assert_eq!(worker.join().unwrap(), expected);
        assert_eq!(host.requests(), REQUESTS[..requests]);
        assert_eq!(host.live(), 0);
        assert_eq!(origin.count(), origin_count, "the old thread was woken");
    }
    assert_eq!(Arc::strong_count(&revision), 1);
}
