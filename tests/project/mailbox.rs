//! Issue #4158: a scoped stateful worker around one exported Project handler.

use crate::temp_dir::TempDir;
use semaprax::cleanup_plan::{ContractPhase, StatusCase};
use semaprax::conformance::NormalizedStatus;
use semaprax::project::{with_authenticated_project, ProjectRevision};
use semaprax::structured_tasks::mailbox::{
    Config, Failure, Outcome, Policy, Reject, Reply, Report, Service, Target, Worker,
};
use std::path::Path;
use std::sync::{Arc, Barrier};

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "mailbox"
version = "1.0.0"

[modules]
entry = "mailbox.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["mailbox.tests"]

[exports]
web = ["mailbox.apply", "mailbox.flag", "mailbox.unary"]
"#;

/// Messages append decimal digits, so the state shows their handling order.
/// The named messages below fail after the candidate state was computed.
const APP: &str = r#"module mailbox.app;
@id("mailbox.descend") fn descend(depth: i64) -> i64 {
    if depth == 0 { 0 } else { descend(depth - 1) + 1 }
}
@id("mailbox.spin") fn spin(count: i64) -> i64 {
    let mut left = count;
    while left > 0 { left = left - 1; 0 }
    left
}
@id("mailbox.apply") fn apply(state: i64, message: i64) -> i64
    requires message != 50
    ensures result >= 0
{
    let candidate = state * 10 + message;
    let guarded = candidate + 0 / (message - 13);
    if message == 99 { descend(300) } else { if message == 77 { spin(100000) } else { guarded } }
}
@id("mailbox.flag") fn flag(state: i64, message: i64) -> bool { state == message }
@id("mailbox.unary") fn unary(state: i64) -> i64 { state }
@id("mailbox.hidden") fn hidden(state: i64, message: i64) -> i64 { state + message }
@id("mailbox.main") fn main() -> i64 { hidden(0, 0) }
"#;

const TESTS: &str = r#"module mailbox.tests;
@id("mailbox.tests.main") fn main() -> i64 { 0 }
"#;

const DIVIDES_BY_ZERO: i64 = 13;
const BREAKS_REQUIRES: i64 = 50;
const EXHAUSTS_STEPS: i64 = 77;
const EXHAUSTS_DEPTH: i64 = 99;
const BREAKS_ENSURES: i64 = -1000;

const CONFIG: Config = Config {
    initial: 0,
    capacity: 8,
    policy: Policy::Stop,
    max_steps: 100_000,
};

fn load(manifest: &str, app: &str) -> Result<Arc<ProjectRevision>, String> {
    let root = TempDir::new("mailbox-project");
    std::fs::create_dir(root.join("src")).unwrap();
    let path = root.join("semaprax.toml");
    std::fs::write(&path, manifest).unwrap();
    for (name, source) in [("app.spx", app), ("tests.spx", TESTS)] {
        let parsed = semaprax::parse(source, Path::new(name)).unwrap();
        std::fs::write(
            root.join("src").join(name),
            semaprax::format::canonical(&parsed),
        )
        .unwrap();
    }
    with_authenticated_project(&path, |snapshot| {
        snapshot.check()?;
        Ok(snapshot.retain_revision())
    })
    .map_err(|errors| format!("{errors:?}"))
}

fn service(revision: &ProjectRevision) -> Service<'_> {
    Service::prepare(revision, "mailbox.apply", Target::Interpreter).unwrap()
}

/// Every successful run must also replay exactly.
fn run(service: &Service<'_>, config: Config, body: impl FnOnce(&mut Worker<'_>)) -> Report {
    let report = service.run(config, body).unwrap();
    service.replay(&report).unwrap();
    report
}

fn send_all(worker: &Worker<'_>, messages: &[i64]) {
    for (ticket, message) in messages.iter().enumerate() {
        assert_eq!(
            worker.sender(7).try_send(*message),
            Ok(u32::try_from(ticket).unwrap())
        );
    }
}

fn reply(ticket: u32, generation: u8, outcome: Outcome) -> Reply {
    Reply {
        ticket,
        sender: 7,
        generation,
        outcome,
    }
}

fn arithmetic(case: StatusCase) -> Outcome {
    Outcome::Failed(Failure::Language(NormalizedStatus::arithmetic(case)))
}

fn contract(phase: ContractPhase) -> Outcome {
    Outcome::Failed(Failure::Language(NormalizedStatus::contract(phase)))
}

#[test]
fn two_concurrent_senders_share_a_bounded_mailbox_in_ticket_order() {
    let revision = load(MANIFEST, APP).unwrap();
    let service = service(&revision);
    let report = run(&service, CONFIG, |worker| {
        let barrier = Barrier::new(2);
        let attempt = |id: u8, messages: [i64; 6]| {
            let sender = worker.sender(id);
            let barrier = &barrier;
            move || {
                barrier.wait();
                messages.map(|message| sender.try_send(message))
            }
        };
        let (left, right) = (
            attempt(1, [1, 1, 1, 1, 1, 1]),
            attempt(2, [2, 2, 2, 2, 2, 2]),
        );
        let results = std::thread::scope(|scope| {
            let left = scope.spawn(left);
            let right = scope.spawn(right);
            [left.join().unwrap(), right.join().unwrap()].concat()
        });
        let mut tickets: Vec<u32> = results.iter().filter_map(|r| r.clone().ok()).collect();
        tickets.sort_unstable();
        assert_eq!(tickets, (0..8).collect::<Vec<_>>());
        let full = results.iter().filter(|r| **r == Err(Reject::Full)).count();
        assert_eq!(full, 4);
    });

    // One reply per ticket; each handler saw only its predecessor's state.
    assert_eq!(report.replies.len(), 8);
    let mut state = 0;
    for (ticket, reply) in report.replies.iter().enumerate() {
        assert_eq!(reply.ticket as usize, ticket);
        assert!(matches!(reply.sender, 1 | 2));
        state = state * 10 + i64::from(reply.sender);
        assert_eq!(reply.outcome, Outcome::Committed(state));
        assert_eq!(reply.generation, 0);
    }
    assert_eq!((report.state, report.generation), (state, 0));
    assert_eq!(report.handler, "mailbox.apply");
    assert_eq!(report.revision, revision.project_revision());
    assert_eq!(report.config, CONFIG);
}

#[test]
fn a_step_frees_one_slot_and_refused_sends_leave_no_trace() {
    let revision = load(MANIFEST, APP).unwrap();
    let service = service(&revision);
    let config = Config {
        capacity: 1,
        ..CONFIG
    };
    let run_with = |overload: bool| {
        run(&service, config, |worker| {
            assert!(!worker.step());
            assert_eq!(worker.sender(1).try_send(4), Ok(0));
            if overload {
                assert_eq!(worker.sender(2).try_send(9), Err(Reject::Full));
            }
            assert!(worker.step());
            assert_eq!(worker.sender(2).try_send(5), Ok(1));
            assert!(worker.step());
            assert!(!worker.step());
        })
    };
    let overloaded = run_with(true);
    assert_eq!(overloaded.state, 45);
    assert_eq!(overloaded.replies.len(), 2);
    assert_eq!(overloaded, run_with(false));
}

#[test]
fn restart_keeps_committed_state_and_queue_until_its_budget_is_exhausted() {
    let revision = load(MANIFEST, APP).unwrap();
    let config = Config {
        policy: Policy::Restart { limit: 1 },
        ..CONFIG
    };
    let report = run(&service(&revision), config, |worker| {
        send_all(worker, &[1, DIVIDES_BY_ZERO, 2, BREAKS_REQUIRES, 3, 4]);
        for _ in 0..4 {
            assert!(worker.step());
        }
        // The second failure stopped the worker and settled its queue.
        assert!(!worker.step());
        assert_eq!(worker.sender(7).try_send(5), Err(Reject::Closed));
    });
    // A failed reply names the generation that ran it, and is never retried.
    assert_eq!(
        report.replies,
        [
            reply(0, 0, Outcome::Committed(1)),
            reply(1, 0, arithmetic(StatusCase::DivisionByZero)),
            reply(2, 1, Outcome::Committed(12)),
            reply(3, 1, contract(ContractPhase::Requires)),
            reply(4, 1, Outcome::Stopped),
            reply(5, 1, Outcome::Stopped),
        ]
    );
    assert_eq!((report.state, report.generation), (12, 1));
}

#[test]
fn stop_policy_discards_every_failed_candidate_and_flushes_the_queue() {
    let revision = load(MANIFEST, APP).unwrap();
    let service = service(&revision);
    for (message, max_steps, outcome) in [
        (
            DIVIDES_BY_ZERO,
            100_000,
            arithmetic(StatusCase::DivisionByZero),
        ),
        (BREAKS_ENSURES, 100_000, contract(ContractPhase::Ensures)),
        (EXHAUSTS_STEPS, 1_000, Outcome::Failed(Failure::Steps)),
        (EXHAUSTS_DEPTH, 100_000, Outcome::Failed(Failure::Depth)),
    ] {
        let config = Config {
            max_steps,
            ..CONFIG
        };
        let report = run(&service, config, |worker| {
            send_all(worker, &[6, message, 7]);
        });
        assert_eq!(
            report.replies,
            [
                reply(0, 0, Outcome::Committed(6)),
                reply(1, 0, outcome),
                reply(2, 0, Outcome::Stopped),
            ]
        );
        assert_eq!((report.state, report.generation), (6, 0));
    }
}

#[test]
fn close_drains_accepted_work_and_cancel_settles_it_without_running() {
    let revision = load(MANIFEST, APP).unwrap();
    let service = service(&revision);
    let closed = run(&service, CONFIG, |worker| {
        send_all(worker, &[1, 2]);
        worker.close();
        assert_eq!(worker.sender(7).try_send(3), Err(Reject::Closed));
        // Explicit draining may stop early; scope exit finishes it.
        assert!(worker.step());
    });
    assert_eq!(
        closed.replies,
        [
            reply(0, 0, Outcome::Committed(1)),
            reply(1, 0, Outcome::Committed(12)),
        ]
    );
    assert_eq!(closed.state, 12);

    let cancelled = run(&service, CONFIG, |worker| {
        send_all(worker, &[1, 2, DIVIDES_BY_ZERO]);
        assert!(worker.step());
        worker.cancel();
        assert!(!worker.step());
        assert_eq!(worker.sender(7).try_send(3), Err(Reject::Closed));
    });
    assert_eq!(
        cancelled.replies,
        [
            reply(0, 0, Outcome::Committed(1)),
            reply(1, 0, Outcome::Cancelled),
            reply(2, 0, Outcome::Cancelled),
        ]
    );
    assert_eq!((cancelled.state, cancelled.generation), (1, 0));
}

#[test]
fn accepted_sends_have_a_total_limit() {
    let revision = load(MANIFEST, APP).unwrap();
    let report = service(&revision)
        .run(CONFIG, |worker| {
            for ticket in 0..1024 {
                assert_eq!(worker.sender(0).try_send(0), Ok(ticket));
                assert!(worker.step());
            }
            assert_eq!(worker.sender(255).try_send(0), Err(Reject::Limit));
        })
        .unwrap();
    assert_eq!(report.replies.len(), 1024);
}

#[test]
fn invalid_configuration_never_enters_the_scope() {
    let revision = load(MANIFEST, APP).unwrap();
    let service = service(&revision);
    let sized = |capacity| Config { capacity, ..CONFIG };
    let fuelled = |max_steps| Config {
        max_steps,
        ..CONFIG
    };
    let restarting = |limit| Config {
        policy: Policy::Restart { limit },
        ..CONFIG
    };
    for config in [
        sized(0),
        sized(65),
        fuelled(0),
        fuelled(1_000_001),
        restarting(0),
        restarting(17),
    ] {
        let result = service.run(config, |_| panic!("entered with {config:?}"));
        assert!(result.is_err(), "{config:?}");
    }
    for config in [sized(1), sized(64), fuelled(1_000_000), restarting(16)] {
        run(&service, config, |_| {});
    }
}

#[test]
fn unsupported_targets_and_handlers_are_refused_before_dispatch() {
    let revision = load(MANIFEST, APP).unwrap();
    for (id, target) in [
        ("mailbox.apply", Target::Native),
        ("mailbox.apply", Target::Web),
        ("mailbox.flag", Target::Interpreter),
        ("mailbox.unary", Target::Interpreter),
        // Linked through `main` with the right signature, but not exported.
        ("mailbox.hidden", Target::Interpreter),
        ("mailbox.absent", Target::Interpreter),
    ] {
        let errors = Service::prepare(&revision, id, target)
            .err()
            .unwrap_or_else(|| panic!("admitted {id}"));
        assert_eq!(errors[0].code, "SPX-H008", "{id}: {errors:?}");
    }
}

/// Project admission may refuse an effectful export before the mailbox sees
/// it. Either way no service exists; the pure control must still prepare.
#[test]
fn a_handler_with_provider_authority_yields_no_service() {
    let manifest = MANIFEST.replace(
        "[\"mailbox.apply\", \"mailbox.flag\", \"mailbox.unary\"]",
        "[\"mailbox.apply\"]",
    );
    assert_ne!(manifest, MANIFEST);
    let app = |permit: &str, uses: &str| {
        format!(
            "module mailbox.app;\n{permit}\n\
             @id(\"mailbox.apply\") fn apply(state: i64, message: i64) -> i64 {uses} {{ state + message }}\n\
             @id(\"mailbox.main\") fn main() -> i64 {{ 0 }}\n"
        )
    };
    let pure = load(&manifest, &app("", "")).unwrap();
    service(&pure);
    if let Ok(revision) = load(
        &manifest,
        &app("permit { clock.read }", "uses { clock.read }"),
    ) {
        let errors = Service::prepare(&revision, "mailbox.apply", Target::Interpreter)
            .err()
            .expect("an effectful handler must be refused");
        assert_eq!(errors[0].code, "SPX-H008", "{errors:?}");
    }
}

#[test]
fn replay_refuses_an_altered_report_or_another_revision() {
    let revision = load(MANIFEST, APP).unwrap();
    let original = service(&revision);
    let config = Config {
        policy: Policy::Restart { limit: 2 },
        ..CONFIG
    };
    let report = run(&original, config, |worker| {
        send_all(worker, &[1, DIVIDES_BY_ZERO, 2]);
    });
    let edits: [(&str, fn(&mut Report)); 10] = [
        ("revision", |r| r.revision.push('0')),
        ("handler", |r| r.handler = "mailbox.hidden".to_owned()),
        ("initial", |r| r.config.initial = 1),
        ("policy", |r| r.config.policy = Policy::Stop),
        ("action removed", |r| {
            r.actions.remove(0);
        }),
        ("actions reordered", |r| r.actions.swap(0, 1)),
        ("reply removed", |r| {
            r.replies.pop();
        }),
        ("stale generation", |r| r.replies[2].generation = 0),
        ("state", |r| r.state += 1),
        ("generation", |r| r.generation += 1),
    ];
    for (label, edit) in edits {
        let mut altered = report.clone();
        edit(&mut altered);
        assert_ne!(altered, report, "{label}");
        assert!(original.replay(&altered).is_err(), "{label}");
    }

    // The handler is unchanged, so only the revision binding can refuse.
    let changed = APP.replace("hidden(0, 0)", "hidden(0, 1)");
    assert_ne!(changed, APP);
    let successor = load(MANIFEST, &changed).unwrap();
    assert!(service(&successor).replay(&report).is_err());
    original.replay(&report).unwrap();
}

// Issue #4192 exercises the live Rust host loop with the same checked handler.
mod timed {
    use super::*;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(10);

    #[test]
    fn poll_then_wait_and_submit_again_in_each_fresh_scope() {
        let revision = load(MANIFEST, APP).unwrap();
        let service = service(&revision);
        let config = Config {
            capacity: 1,
            ..CONFIG
        };
        for digit in [3, 5, 9] {
            let first = reply(0, 0, Outcome::Committed(digit));
            let second = reply(1, 0, Outcome::Committed(digit * 10 + 2));
            let report = service
                .serve(config, |client| {
                    let request = client.try_send(7, digit).unwrap();
                    assert_eq!(request.ticket(), 0);
                    // The loop can finish before either poll, even for zero timeout.
                    for timeout in [Duration::ZERO, Duration::from_nanos(1)] {
                        if let Some(ready) = request.wait_timeout(timeout) {
                            assert_eq!(ready, first);
                        }
                    }
                    assert_eq!(request.wait_timeout(WAIT).as_ref(), Some(&first));
                    let next = client.try_send(7, 2).unwrap();
                    assert_eq!(next.ticket(), 1);
                    client.close();
                    assert_eq!(client.try_send(7, 4).err(), Some(Reject::Closed));
                    assert_eq!(next.wait_timeout(WAIT).as_ref(), Some(&second));
                    assert_eq!(request.wait_timeout(Duration::ZERO).as_ref(), Some(&first));
                })
                .unwrap();
            assert_eq!(report.replies, [first, second]);
            service.replay(&report).unwrap();
        }
    }

    #[test]
    fn concurrent_clients_receive_their_own_fifo_results() {
        let revision = load(MANIFEST, APP).unwrap();
        let service = service(&revision);
        let mut received = Vec::new();
        let report = service
            .serve(CONFIG, |client| {
                std::thread::scope(|scope| {
                    let handles: Vec<_> = (1..=8u8)
                        .map(|sender| {
                            scope.spawn(move || {
                                let pending = client.try_send(sender, i64::from(sender)).unwrap();
                                let ready = pending.wait_timeout(WAIT).unwrap();
                                assert_eq!(
                                    (ready.ticket, ready.sender),
                                    (pending.ticket(), sender)
                                );
                                ready
                            })
                        })
                        .collect();
                    for handle in handles {
                        received.push(handle.join().unwrap());
                    }
                });
            })
            .unwrap();
        assert_eq!(report.replies.len(), 8);
        for ready in received {
            assert_eq!(report.replies[ready.ticket as usize], ready);
        }
        let mut state = 0;
        for (ticket, ready) in report.replies.iter().enumerate() {
            assert_eq!(ready.ticket as usize, ticket);
            state = state * 10 + i64::from(ready.sender);
            assert_eq!(ready.outcome, Outcome::Committed(state));
        }
        assert_eq!(report.state, state);
        service.replay(&report).unwrap();
    }

    #[test]
    fn oversized_batch_is_refused_atomically_and_scope_exit_drains() {
        let revision = load(MANIFEST, APP).unwrap();
        let service = service(&revision);
        let config = Config {
            capacity: 2,
            ..CONFIG
        };
        let report = service
            .serve(config, |client| {
                assert!(client.try_send_batch(7, &[]).unwrap().is_empty());
                assert_eq!(
                    client.try_send_batch(7, &[9, 8, 7]).err(),
                    Some(Reject::Full)
                );
                let batch = client.try_send_batch(7, &[4, 2]).unwrap();
                assert_eq!(batch.len(), 2);
                assert_eq!((batch[0].ticket(), batch[1].ticket()), (0, 1));
            })
            .unwrap();
        assert_eq!(
            report.replies,
            [
                reply(0, 0, Outcome::Committed(4)),
                reply(1, 0, Outcome::Committed(42)),
            ]
        );
        service.replay(&report).unwrap();
    }

    #[test]
    fn cancellation_settles_a_fifo_suffix_and_closes_admission() {
        let revision = load(MANIFEST, APP).unwrap();
        let service = service(&revision);
        let mut received = Vec::new();
        let report = service
            .serve(CONFIG, |client| {
                let batch = client.try_send_batch(7, &[1; 8]).unwrap();
                client.cancel();
                assert_eq!(client.try_send(7, 2).err(), Some(Reject::Closed));
                assert_eq!(client.try_send_batch(7, &[]).err(), Some(Reject::Closed));
                for pending in batch {
                    received.push(pending.wait_timeout(WAIT).unwrap());
                }
            })
            .unwrap();
        assert_eq!(received.len(), 8);
        assert_eq!(report.replies, received);
        // Any prefix may already have run by the time cancellation wins the lock.
        let mut state = 0;
        let mut cancelled = false;
        for (ticket, ready) in received.iter().enumerate() {
            cancelled |= ready.outcome == Outcome::Cancelled;
            let expected = if cancelled {
                Outcome::Cancelled
            } else {
                state = state * 10 + 1;
                Outcome::Committed(state)
            };
            assert_eq!(*ready, reply(u32::try_from(ticket).unwrap(), 0, expected));
        }
        assert_eq!(report.state, state);
        service.replay(&report).unwrap();
    }

    #[test]
    fn restart_rolls_back_then_stop_settles_the_tail_and_replay_detects_tampering() {
        let revision = load(MANIFEST, APP).unwrap();
        let service = service(&revision);
        let config = Config {
            policy: Policy::Restart { limit: 1 },
            ..CONFIG
        };
        let expected = [
            reply(0, 0, Outcome::Committed(1)),
            reply(1, 0, arithmetic(StatusCase::DivisionByZero)),
            reply(2, 1, Outcome::Committed(12)),
            reply(3, 1, contract(ContractPhase::Requires)),
            reply(4, 1, Outcome::Stopped),
        ];
        let mut report = service
            .serve(config, |client| {
                let batch = client
                    .try_send_batch(7, &[1, DIVIDES_BY_ZERO, 2, BREAKS_REQUIRES, 3])
                    .unwrap();
                assert_eq!(batch.len(), expected.len());
                for (pending, ready) in batch.iter().zip(&expected).rev() {
                    assert_eq!(pending.wait_timeout(WAIT).as_ref(), Some(ready));
                }
                assert_eq!(client.try_send(7, 4).err(), Some(Reject::Closed));
            })
            .unwrap();
        assert_eq!(report.replies, expected);
        assert_eq!((report.state, report.generation), (12, 1));
        service.replay(&report).unwrap();
        report.replies[2].generation = 0;
        assert!(service.replay(&report).is_err());
    }

    #[test]
    fn client_unwind_propagates_and_service_can_run_again() {
        let revision = load(MANIFEST, APP).unwrap();
        let service = service(&revision);
        let invalid = Config {
            capacity: 0,
            ..CONFIG
        };
        assert!(service
            .serve(invalid, |_| panic!("invalid scope entered"))
            .is_err());
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            service.serve(CONFIG, |client| {
                client.try_send_batch(7, &[3, 4]).unwrap();
                panic!("client unwind");
            })
        }))
        .unwrap_err();
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"client unwind"));
        let report = service
            .serve(CONFIG, |client| {
                let pending = client.try_send(7, 5).unwrap();
                assert_eq!(
                    pending.wait_timeout(WAIT),
                    Some(reply(0, 0, Outcome::Committed(5)))
                );
            })
            .unwrap();
        service.replay(&report).unwrap();
    }
}
