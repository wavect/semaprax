//! Checked, scoped HTTP tasks. Each request carries one exact URL grant.
//! The caller owns transport and supplies either a recorded exchange or a
//! cooperative provider. No transport authority is discovered at runtime.
mod admission;
mod provider;

pub use super::pipeline::Cancellation;
use crate::{diagnostic::Diagnostic, hir::ResolvedProgram, network_provider::HttpFailure};
use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A read-only view of the parent's cancellation and monotonic deadline.
pub struct Context<'a> {
    deadline: Instant,
    cancel: &'a Cancellation,
}

impl Context<'_> {
    pub fn remaining(&self) -> Option<Duration> {
        if self.cancel.is_cancelled() {
            return None;
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
    }

    pub fn check(&self) -> Result<(), Failure> {
        if self.cancel.is_cancelled() {
            Err(Failure::Cancelled)
        } else if Instant::now() >= self.deadline {
            Err(Failure::Timeout)
        } else {
            Ok(())
        }
    }
}

/// A trusted, single-use GET. Bound every read and write by the remaining
/// time, check cancellation during waits, and do not follow redirects.
/// An uncooperative implementation delays the mandatory join.
pub trait Transport: Send {
    fn get(&mut self, url: &str, max: usize, context: &Context<'_>)
        -> Result<Vec<u8>, HttpFailure>;
    fn settle(&mut self) {}
}

pub enum Source {
    Live(Box<dyn Transport>),
    Recorded(Result<Vec<u8>, HttpFailure>),
}

pub struct Child {
    pub id: String,
    pub url: String,
    pub max: usize,
    pub source: Source,
}

pub struct Grant {
    pub id: String,
    pub url: String,
    pub max: usize,
}

pub struct Limits {
    pub workers: usize,
    pub max_calls: usize,
    pub max_bytes: usize,
    pub max_steps: usize,
    pub timeout: Duration,
    pub recorded_only: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    Denied,
    Budget,
    Cancelled,
    Timeout,
    Start,
    Panicked,
    Http(HttpFailure),
    Language(crate::conformance::NormalizedStatus),
    Rejected,
    TooLarge,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Outcome {
    pub result: Result<bool, Failure>,
    pub calls: usize,
    pub bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Report {
    pub joined: Result<bool, Failure>,
    pub outcomes: Vec<Outcome>,
    pub reserved_bytes: usize,
    pub reserved_calls: usize,
}

pub struct Batch<'a> {
    program: &'a ResolvedProgram,
    ids: Vec<String>,
    join: usize,
}

impl<'a> Batch<'a> {
    pub fn prepare(program: &'a ResolvedProgram, id: &str) -> Result<Self, Vec<Diagnostic>> {
        let (ids, join) = admission::inspect(program, id)?;
        Ok(Self { program, ids, join })
    }

    /// Supply children in declaration order. Reserve only authorized work.
    /// No worker sees another child's provider or the parent's grants.
    pub fn run(
        &self,
        limits: &Limits,
        grants: &[Grant],
        children: Vec<Child>,
        cancel: &Cancellation,
    ) -> Report {
        let start = Instant::now();
        if children.len() != self.ids.len()
            || grants.len() > 32
            || !(1..=4).contains(&limits.workers)
            || !(1..=32).contains(&limits.max_calls)
            || !(1..=1_048_576).contains(&limits.max_bytes)
            || !(1..=1_000_000).contains(&limits.max_steps)
            || limits.timeout.is_zero()
            || limits.timeout > super::MAX_HTTPS_TASK_DEADLINE
        {
            return Report {
                joined: Err(Failure::Budget),
                outcomes: children
                    .into_iter()
                    .map(|child| provider::refuse(child, Failure::Budget))
                    .collect(),
                reserved_bytes: 0,
                reserved_calls: 0,
            };
        }
        let context = Context {
            deadline: start + limits.timeout,
            cancel,
        };
        let mut outcomes = vec![None; children.len()];
        let mut admitted = VecDeque::new();
        let mut reserved_bytes = 0;
        let recorded = limits.recorded_only
            || self
                .program
                .permits
                .iter()
                .any(|p| p == crate::source_command::RECORDED_HTTPS_EFFECT);
        for (index, child) in children.into_iter().enumerate() {
            let rejection = if child.id != self.ids[index] || !authorized(&child, grants, recorded)
            {
                Some(Failure::Denied)
            } else if admitted.len() >= limits.max_calls
                || child.max > limits.max_bytes - reserved_bytes
            {
                Some(Failure::Budget)
            } else {
                context.check().err()
            };
            if let Some(reason) = rejection {
                outcomes[index] = Some(provider::refuse(child, reason));
            } else {
                reserved_bytes += child.max;
                admitted.push_back((index, child));
            }
        }
        let reserved_calls = admitted.len();
        let jobs = Mutex::new(admitted);
        let results = Mutex::new(outcomes);
        let worker = || loop {
            let next = jobs
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front();
            let Some((index, child)) = next else { break };
            let outcome = match context.check() {
                Ok(()) => provider::execute(self.program, child, &context, limits.max_steps),
                Err(e) => provider::refuse(child, e),
            };
            results.lock().unwrap_or_else(PoisonError::into_inner)[index] = Some(outcome);
        };
        std::thread::scope(|scope| {
            for _ in 0..limits.workers.min(reserved_calls) {
                if std::thread::Builder::new()
                    .stack_size(crate::interpreter::evaluation_stack_bytes())
                    .spawn_scoped(scope, worker)
                    .is_err()
                {
                    break;
                }
            }
        });
        // With no available worker, nothing was dispatched. Never retry an
        // operation whose transport may already have started.
        let mut results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
        for (index, child) in jobs.into_inner().unwrap_or_else(PoisonError::into_inner) {
            results[index] = Some(provider::refuse(child, Failure::Start));
        }
        let outcomes: Vec<_> = results
            .into_iter()
            .map(|entry| entry.expect("every child settled"))
            .collect();
        let joined = outcomes
            .iter()
            .try_for_each(|outcome| outcome.result.clone().map(|_| ()))
            .and_then(|_| context.check())
            .and_then(|_| outcomes[self.join].result.clone());
        Report {
            joined,
            outcomes,
            reserved_bytes,
            reserved_calls,
        }
    }
}

fn authorized(child: &Child, grants: &[Grant], recorded: bool) -> bool {
    if child.url.len() > 2048
        || !(1..=65_536).contains(&child.max)
        || (recorded && !matches!(&child.source, Source::Recorded(_)))
    {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(&child.url) else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.as_str() == child.url
        && grants
            .iter()
            .any(|grant| grant.id == child.id && grant.url == child.url && child.max <= grant.max)
}
