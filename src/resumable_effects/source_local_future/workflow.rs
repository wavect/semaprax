//! Bounded multi-stage workflow over the one-site checked Future profile.
//!
//! A workflow chains `1..=32` invocations of the one selected checked
//! function under one immutable Project revision and one provider grant. Each
//! invocation receives the previous result as its seed and makes exactly one
//! host call. The caller supplies the executor and the `stop` future that
//! stands for cancellation and timeout; nothing here spawns, blocks, or reads
//! a clock.
//!
//! Ownership and settlement:
//!
//! - The grant holds at most one waker per live workflow and releases it on
//!   settlement, drop, or revocation. Revocation wakes every waiter after the
//!   grant lock is released. The host and stop futures own their own wakeups.
//! - The grant is checked on construction, at the start of every poll, and
//!   again before a host answer resumes checked code. A host answer observed
//!   after revocation is discarded; the host effect itself is not undone.
//! - `stop` is polled before the host future, so it wins when both are ready.
//! - A host error, handler or future panic, language failure, and exhausted
//!   fuel settle the workflow immediately; no later stage starts.
//! - Settling drops the handler, the pending host future, the stop future,
//!   and the retained revision. Later polls yield [`Failure::Settled`].
//! - After a stage that is not the last, the workflow wakes itself and
//!   returns `Pending`, so one poll runs at most one stage of checked code.
//!
//! The returned future is `Send` exactly when the handler, its future, and
//! the stop future are; compiler-owned state is plain owned data.

use super::{invalid, SourceLocalFutureFailure};
use crate::diagnostic::Diagnostic;
use crate::interpreter::resumable::{resume_resumable_effect, run_resumable_effect, ResumableStep};
use crate::interpreter::{ArgumentValue, MAX_STEPS_LIMIT};
use crate::project::ProjectRevision;
use crate::resumable_effects::lowering::{ResumableStateId, ResumableSuspensionBinding};
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

/// Most checked invocations one workflow may chain.
pub const MAX_STAGES: u8 = 32;

/// Revocable provider authority for one generation. Clones share revocation.
#[derive(Clone, Debug)]
pub struct Grant(Arc<GrantShared>);

#[derive(Debug)]
struct GrantShared {
    generation: u64,
    state: Mutex<GrantState>,
}

#[derive(Debug, Default)]
struct GrantState {
    revoked: bool,
    next_waiter: u64,
    waiters: Vec<(u64, Waker)>,
}

impl Grant {
    /// Generation `0` is reserved as invalid.
    pub fn new(generation: u64) -> Option<Self> {
        (generation != 0).then(|| {
            Self(Arc::new(GrantShared {
                generation,
                state: Mutex::default(),
            }))
        })
    }

    pub fn generation(&self) -> u64 {
        self.0.generation
    }

    /// Permanently revoke this grant and wake every waiting workflow.
    pub fn revoke(&self) {
        let waiters = {
            let mut state = self.state();
            state.revoked = true;
            std::mem::take(&mut state.waiters)
        };
        for (_, waker) in waiters {
            waker.wake();
        }
    }

    // No waker, handler, or destructor with caller code runs under this lock,
    // so a poisoned lock still guards consistent state.
    fn state(&self) -> MutexGuard<'_, GrantState> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn live(&self, expected_generation: u64) -> bool {
        self.0.generation == expected_generation && !self.state().revoked
    }

    fn enroll(&self) -> u64 {
        let mut state = self.state();
        state.next_waiter += 1;
        state.next_waiter
    }

    /// Check liveness and leave `waker` registered for revocation. Waker
    /// clone and drop run outside the lock; revocation is rechecked under it.
    fn observe(&self, expected_generation: u64, waiter: u64, waker: &Waker) -> bool {
        if self.0.generation != expected_generation {
            return false;
        }
        {
            let state = self.state();
            if state.revoked {
                return false;
            }
            if state
                .waiters
                .iter()
                .any(|(id, held)| *id == waiter && held.will_wake(waker))
            {
                return true;
            }
        }
        let mut fresh = waker.clone();
        let mut state = self.state();
        if state.revoked {
            drop(state);
            return false;
        }
        match state.waiters.iter_mut().find(|(id, _)| *id == waiter) {
            Some((_, held)) => std::mem::swap(held, &mut fresh),
            None => {
                state.waiters.push((waiter, fresh));
                return true;
            }
        }
        drop(state);
        true
    }

    fn forget(&self, waiter: u64) {
        let stale = {
            let mut state = self.state();
            let index = state.waiters.iter().position(|(id, _)| *id == waiter);
            index.map(|index| state.waiters.swap_remove(index))
        };
        drop(stale);
    }
}

/// Why the caller-supplied stop future ended the workflow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    Cancelled,
    TimedOut,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure<E> {
    /// The host operation returned its own typed error.
    Host(E),
    /// Checked code failed, ran out of fuel, or was refused on replay.
    Source(SourceLocalFutureFailure),
    /// The grant was revoked or is not the expected generation.
    Revoked,
    Cancelled,
    TimedOut,
    /// The handler, its future, or the stop future panicked.
    Panicked,
    /// The workflow was polled after it had already settled.
    Settled,
}

/// The one suspended checked invocation of the current stage.
struct Site {
    seed: i64,
    request: i64,
    state: ResumableStateId,
    binding: ResumableSuspensionBinding,
}

fn source_failure(step: ResumableStep) -> SourceLocalFutureFailure {
    match step {
        ResumableStep::LanguageFailure(status) => SourceLocalFutureFailure::LanguageFailure(status),
        ResumableStep::FuelExhausted => SourceLocalFutureFailure::FuelExhausted,
        ResumableStep::CallDepthExceeded => SourceLocalFutureFailure::CallDepthExceeded,
        _ => SourceLocalFutureFailure::EvaluationRejected,
    }
}

fn suspended(seed: i64, step: ResumableStep) -> Result<Site, SourceLocalFutureFailure> {
    match step {
        ResumableStep::Suspended {
            state,
            binding,
            request: ArgumentValue::Int(request),
        } => Ok(Site {
            seed,
            request,
            state,
            binding,
        }),
        other => Err(source_failure(other)),
    }
}

fn guarded<T, E>(call: impl FnOnce() -> T) -> Result<T, Failure<E>> {
    catch_unwind(AssertUnwindSafe(call)).map_err(|_| Failure::Panicked)
}

struct Live<H, F, S> {
    revision: Arc<ProjectRevision>,
    function_id: String,
    max_steps: usize,
    remaining: u8,
    site: Site,
    handler: H,
    pending: Option<Pin<Box<F>>>,
    stop: Pin<Box<S>>,
}

impl<H, F, E, S> Live<H, F, S>
where
    H: FnMut(i64) -> F,
    F: Future<Output = Result<i64, E>>,
    S: Future<Output = Stop>,
{
    fn advance(
        &mut self,
        grant: &Grant,
        expected_generation: u64,
        waiter: u64,
        cx: &mut Context<'_>,
    ) -> Poll<Result<i64, Failure<E>>> {
        if !grant.observe(expected_generation, waiter, cx.waker()) {
            return Poll::Ready(Err(Failure::Revoked));
        }
        match guarded::<_, E>(|| self.stop.as_mut().poll(cx))? {
            Poll::Ready(Stop::Cancelled) => return Poll::Ready(Err(Failure::Cancelled)),
            Poll::Ready(Stop::TimedOut) => return Poll::Ready(Err(Failure::TimedOut)),
            Poll::Pending => {}
        }
        // The stop future and handler can themselves revoke the grant.
        if !grant.live(expected_generation) {
            return Poll::Ready(Err(Failure::Revoked));
        }
        let pending = match &mut self.pending {
            Some(pending) => pending,
            empty => {
                let (handler, request) = (&mut self.handler, self.site.request);
                let next = guarded::<_, E>(|| handler(request))?;
                if !grant.live(expected_generation) {
                    return Poll::Ready(Err(Failure::Revoked));
                }
                empty.insert(Box::pin(next))
            }
        };
        let answer = match guarded::<_, E>(|| pending.as_mut().poll(cx))? {
            Poll::Ready(answer) => answer,
            Poll::Pending => return Poll::Pending,
        };
        self.pending = None;
        let answer = answer.map_err(Failure::Host)?;
        if !grant.live(expected_generation) {
            return Poll::Ready(Err(Failure::Revoked));
        }
        let program = self.revision.public_api_program();
        let rejected =
            |_: Vec<Diagnostic>| Failure::<E>::Source(SourceLocalFutureFailure::EvaluationRejected);
        let resumed = resume_resumable_effect(
            program,
            &self.function_id,
            &[ArgumentValue::Int(self.site.seed)],
            &self.site.state,
            &self.site.binding,
            &ArgumentValue::Int(self.site.request),
            &ArgumentValue::Int(answer),
            self.max_steps,
        )
        .map_err(rejected)?;
        let value = match resumed.step {
            ResumableStep::Completed {
                result: ArgumentValue::Int(value),
                ..
            } => value,
            other => return Poll::Ready(Err(Failure::Source(source_failure(other)))),
        };
        if !grant.live(expected_generation) {
            return Poll::Ready(Err(Failure::Revoked));
        }
        self.remaining -= 1;
        if self.remaining == 0 {
            return Poll::Ready(Ok(value));
        }
        let next = run_resumable_effect(
            program,
            &self.function_id,
            &[ArgumentValue::Int(value)],
            self.max_steps,
        )
        .map_err(rejected)?;
        self.site = suspended(value, next.step).map_err(Failure::<E>::Source)?;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

struct Workflow<H, F, S> {
    grant: Grant,
    expected_generation: u64,
    waiter: u64,
    live: Option<Live<H, F, S>>,
}

// The host and stop futures are boxed and the handler is never pinned.
impl<H, F, S> Unpin for Workflow<H, F, S> {}

impl<H, F, S> Drop for Workflow<H, F, S> {
    fn drop(&mut self) {
        self.grant.forget(self.waiter);
    }
}

impl<H, F, E, S> Future for Workflow<H, F, S>
where
    H: FnMut(i64) -> F,
    F: Future<Output = Result<i64, E>>,
    S: Future<Output = Stop>,
{
    type Output = Result<i64, Failure<E>>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let Some(live) = this.live.as_mut() else {
            return Poll::Ready(Err(Failure::Settled));
        };
        let outcome = live.advance(&this.grant, this.expected_generation, this.waiter, cx);
        if outcome.is_ready() {
            this.live = None;
            this.grant.forget(this.waiter);
        }
        outcome
    }
}

/// Prepare a workflow of `stages` chained checked invocations. The first
/// pure source prefix is evaluated here; no host operation occurs before the
/// first poll.
#[allow(clippy::too_many_arguments)]
pub fn workflow<H, F, E, S>(
    revision: Arc<ProjectRevision>,
    grant: Grant,
    expected_generation: u64,
    seed: i64,
    stages: u8,
    max_steps: usize,
    handler: H,
    stop: S,
) -> Result<impl Future<Output = Result<i64, Failure<E>>>, Vec<Diagnostic>>
where
    H: FnMut(i64) -> F + 'static,
    F: Future<Output = Result<i64, E>> + 'static,
    E: 'static,
    S: Future<Output = Stop> + 'static,
{
    if revision.manifest().project_profile() != crate::project::ProjectProfile::SourceLocalFutureV1
    {
        return Err(invalid(
            "workflow requires the scalar source-local-future.v1 profile",
        ));
    }
    if !(1..=MAX_STAGES).contains(&stages) {
        return Err(invalid(
            "local Future workflow stage count is outside its bounds",
        ));
    }
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(invalid(
            "local Future interpreter fuel is outside its bounds",
        ));
    }
    if !grant.live(expected_generation) {
        return Err(invalid(
            "local Future workflow grant is revoked or not the expected generation",
        ));
    }
    let function_id = revision
        .source_local_future_signature()?
        .function_id()
        .to_owned();
    let first = run_resumable_effect(
        revision.public_api_program(),
        &function_id,
        &[ArgumentValue::Int(seed)],
        max_steps,
    )?;
    let site = suspended(seed, first.step)
        .map_err(|_| invalid("local Future source did not suspend at its selected yield"))?;
    let waiter = grant.enroll();
    Ok(Workflow {
        grant,
        expected_generation,
        waiter,
        live: Some(Live {
            revision,
            function_id,
            max_steps,
            remaining: stages,
            site,
            handler,
            pending: None,
            stop: Box::pin(stop),
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    struct Count(AtomicUsize);
    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Compile-time only: compiler-owned workflow state adds no `!Send` field.
    #[allow(dead_code)]
    fn workflow_is_send_when_caller_types_are<H: Send, F: Send, S: Send>() {
        fn send<T: Send>() {}
        send::<Workflow<H, F, S>>();
        send::<Grant>();
    }

    #[test]
    fn grant_rejects_zero_wakes_each_waiter_once_and_releases_wakers() {
        assert!(Grant::new(0).is_none());
        let grant = Grant::new(7).unwrap();
        assert_eq!(grant.generation(), 7);
        let (first, second) = (grant.enroll(), grant.enroll());
        assert_ne!(first, second);

        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        assert!(!grant.observe(8, first, &waker));
        assert!(grant.observe(7, first, &waker));
        assert!(grant.observe(7, first, &waker));
        assert!(grant.observe(7, second, &waker));
        assert_eq!(grant.state().waiters.len(), 2);

        grant.forget(second);
        assert_eq!(grant.state().waiters.len(), 1);
        grant.clone().revoke();
        assert_eq!(count.0.load(Ordering::SeqCst), 1);
        assert!(grant.state().waiters.is_empty());

        assert!(!grant.live(7));
        assert!(!grant.observe(7, first, &waker));
        grant.revoke();
        assert_eq!(count.0.load(Ordering::SeqCst), 1);
        drop(waker);
        assert_eq!(Arc::strong_count(&count), 1);
    }
}
