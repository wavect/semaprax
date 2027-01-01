//! One admitted child of a structured HTTP batch.
//!
//! The checked function runs in the hosted network interpreter against a
//! provider that serves a single GET of one exact URL. The first failure is
//! sticky, and the injected source settles once on every path, including paths
//! on which the interpreter never reaches its own settlement.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::{Child, Context, Failure, Outcome, Source};
use crate::hir::ResolvedProgram;
use crate::hosted_interpreter::{execute_network_command, HostedCommandInput};
use crate::interpreter::CommandEvaluationOutcome;
use crate::network_provider::{
    HttpFailure, NetworkFailure, NetworkProvider, ProviderConnection, WaitState,
};

/// Run one child to settlement. Every failure keeps the calls and bytes that
/// were already spent.
pub(super) fn execute(
    program: &ResolvedProgram,
    child: Child,
    context: &Context<'_>,
    max_steps: usize,
) -> Outcome {
    if let Err(failure) = context.check() {
        return refuse(child, failure);
    }
    let Child {
        id,
        url,
        max,
        source,
    } = child;
    let mut provider = Restricted {
        url,
        max,
        recorded: matches!(source, Source::Recorded(_)),
        source: Some(source),
        context,
        failure: None,
        settlement_panicked: false,
        calls: 0,
        bytes: 0,
    };
    let evaluated = catch_unwind(AssertUnwindSafe(|| {
        execute_network_command(
            program,
            &id,
            &HostedCommandInput::default(),
            &mut provider,
            max_steps,
        )
    }));
    // The interpreter does not settle when it refuses admission or unwinds.
    provider.settle();

    let evaluated = match evaluated {
        Err(_) => Err(Failure::Panicked),
        Ok(Err(_)) => Err(Failure::Rejected),
        Ok(Ok(command)) => match command.evaluation.outcome {
            // A batch publishes no transcript, so output cannot be dropped
            // silently behind a successful result.
            CommandEvaluationOutcome::ReturnedBool(_)
                if !command.stdout.is_empty() || !command.stderr.is_empty() =>
            {
                Err(Failure::Denied)
            }
            CommandEvaluationOutcome::ReturnedBool(value) => Ok(value),
            CommandEvaluationOutcome::LanguageFailure(status) => Err(Failure::Language(status)),
            CommandEvaluationOutcome::FuelExhausted
            | CommandEvaluationOutcome::CallDepthExceeded => Err(Failure::Budget),
            CommandEvaluationOutcome::GuardError(_) => Err(Failure::Rejected),
        },
    };
    // Selection follows the order of events: the provider operation, the
    // evaluation around it, settlement, then the closing context check.
    let result = match provider.failure.take() {
        Some(failure) => Err(failure),
        None => evaluated.and_then(|value| {
            if provider.settlement_panicked {
                return Err(Failure::Panicked);
            }
            context.check().map(|()| value)
        }),
    };
    Outcome {
        result,
        calls: provider.calls,
        bytes: provider.bytes,
    }
}

/// Settle a child that never starts. A settlement panic cannot replace the
/// failure that the caller selected.
pub(super) fn refuse(child: Child, failure: Failure) -> Outcome {
    let _ = settle_source(child.source);
    Outcome {
        result: Err(failure),
        calls: 0,
        bytes: 0,
    }
}

/// Settle and release one source. Returns false if either step panicked.
fn settle_source(source: Source) -> bool {
    let Source::Live(mut transport) = source else {
        return true;
    };
    let settled = catch_unwind(AssertUnwindSafe(|| transport.settle())).is_ok();
    // Dropped apart from `settle`: a second panic while unwinding would abort.
    let released = catch_unwind(AssertUnwindSafe(move || drop(transport))).is_ok();
    settled && released
}

struct Restricted<'a, 'b> {
    url: String,
    max: usize,
    recorded: bool,
    /// Taken by settlement, which therefore happens at most once.
    source: Option<Source>,
    context: &'a Context<'b>,
    /// The first failure that this provider selected. The program only sees
    /// the HTTP status it maps to.
    failure: Option<Failure>,
    settlement_panicked: bool,
    calls: usize,
    bytes: usize,
}

impl Restricted<'_, '_> {
    fn select(&mut self, failure: Failure) {
        self.failure.get_or_insert(failure);
    }

    fn deny_http(&mut self) -> HttpFailure {
        self.select(Failure::Denied);
        HttpFailure::AuthorityDenied
    }

    fn deny_stream(&mut self) -> NetworkFailure {
        self.select(Failure::Denied);
        NetworkFailure::AuthorityDenied
    }

    /// A context failure has no HTTP status of its own.
    fn check(&mut self) -> Result<(), HttpFailure> {
        self.context.check().map_err(|failure| {
            self.select(failure);
            HttpFailure::TransportFailed
        })
    }
}

// Stream permits are refused before the program starts, because
// `start_invocation` keeps its default of no deadline. The stream operations
// without an override keep their denying defaults.
impl NetworkProvider for Restricted<'_, '_> {
    fn is_recorded_fixture(&self) -> bool {
        self.recorded
    }

    fn https_get(&mut self, url: &str, max: usize) -> Result<Vec<u8>, HttpFailure> {
        if url != self.url {
            return Err(self.deny_http());
        }
        if self.calls != 0 {
            self.select(Failure::Budget);
            return Err(HttpFailure::AuthorityDenied);
        }
        if max > self.max {
            self.select(Failure::Budget);
            return Err(HttpFailure::ResponseTooLarge);
        }
        self.check()?;
        let context = self.context;
        let Some(source) = self.source.as_mut() else {
            return Err(self.deny_http());
        };
        // Charged before dispatch, so a failed or panicking call still counts.
        self.calls += 1;
        let reply = match source {
            Source::Live(transport) => {
                catch_unwind(AssertUnwindSafe(|| transport.get(url, max, context)))
            }
            Source::Recorded(reply) => {
                Ok(std::mem::replace(reply, Err(HttpFailure::AuthorityDenied)))
            }
        };
        match reply {
            Err(_) => {
                self.select(Failure::Panicked);
                Err(HttpFailure::TransportFailed)
            }
            Ok(Err(failure)) => {
                // A transport that stops for the context can only report a
                // transport failure. Any other refusal is its own cause.
                if failure == HttpFailure::TransportFailed {
                    self.check()?;
                }
                self.select(Failure::Http(failure));
                Err(failure)
            }
            Ok(Ok(body)) => {
                self.bytes = body.len();
                self.check()?;
                if body.len() > max {
                    self.select(Failure::TooLarge);
                    return Err(HttpFailure::ResponseTooLarge);
                }
                Ok(body)
            }
        }
    }

    fn https_get_redirect(
        &mut self,
        _: &str,
        _: usize,
        _: bool,
        _: usize,
    ) -> Result<Vec<u8>, HttpFailure> {
        Err(self.deny_http())
    }

    fn https_get_public(
        &mut self,
        _: &str,
        _: usize,
        _: bool,
        _: usize,
    ) -> Result<Vec<u8>, HttpFailure> {
        Err(self.deny_http())
    }

    fn https_post(&mut self, _: &str, _: &[u8], _: usize) -> Result<Vec<u8>, HttpFailure> {
        Err(self.deny_http())
    }

    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        Err(self.deny_stream())
    }

    fn send(&mut self, _: ProviderConnection, _: &[u8]) -> Result<usize, NetworkFailure> {
        Err(self.deny_stream())
    }

    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        Err(self.deny_stream())
    }

    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        Err(self.deny_stream())
    }

    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        Err(self.deny_stream())
    }

    /// A panic is recorded instead of unwinding through the interpreter, which
    /// would lose the outcome it has already selected.
    fn settle(&mut self) {
        if let Some(source) = self.source.take() {
            self.settlement_panicked |= !settle_source(source);
        }
    }
}
