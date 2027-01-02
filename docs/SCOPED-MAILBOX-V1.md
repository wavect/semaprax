# Scoped Mailbox v1

Audience: maintainers, host integrators, and compiler contributors.

Status: Rust host contract for `semaprax::structured_tasks::mailbox`. It adds
no SEMAPRAX syntax, HIR or Graph node, backend lowering, or durable storage.
It extends the [structured tasks runtime](STRUCTURED-TASKS-RUNTIME-V1.md); the
[scoped task model](SCOPED-TASKS-V1.md) still claims no actors or reducers.

A scoped mailbox is one worker that owns one private `i64` state and handles
queued `i64` messages one at a time with a checked, pure SEMAPRAX function:

```spx
@id("counter.update")
fn update(state: i64, message: i64) -> i64 { state + message }
```

The value the handler returns becomes the new committed state and is also the
reply to that message.

## Handler admission

`Service::prepare(revision, id, target)` resolves `id` in
`ProjectRevision::public_api_program()` and returns `Vec<Diagnostic>` with
`SPX-H008` unless all of the following hold:

- the function has that explicit stable `@id` and is an explicit project
  export in the manifest’s `[exports]` list named `web`;
- its signature is exactly `(i64, i64) -> i64`;
- it declares no effects, takes no authority or provider, and captures
  nothing; and
- `target` is `Target::Interpreter`.

`Target::Native` and `Target::Web` are named so that a caller gets a source
diagnostic before execution. The manifest list identifies the public API
closure. Only the retained-call interpreter runs this handler. Its own
admission errors keep their original diagnostic codes. Admission happens before any message is dispatched,
so undeclared provider authority never reaches a handler.

## Surface

```rust
use semaprax::structured_tasks::mailbox::*;

Service::prepare(revision: &ProjectRevision, id: &str, target: Target)
    -> Result<Service<'_>, Vec<Diagnostic>>
Service::run(&self, config: Config, body: impl FnOnce(&mut Worker<'_>))
    -> Result<Report, Error>
Service::replay(&self, receipt: &Report) -> Result<(), Error>

Worker::sender(&self, id: u8) -> Sender<'_>
Worker::step(&mut self) -> bool
Worker::close(&mut self)
Worker::cancel(&mut self)
Sender::try_send(&self, message: i64) -> Result<u32, Reject>
```

| Type | Shape |
| --- | --- |
| `Config` | `initial: i64`, `capacity: usize` (`1..=64`), `policy: Policy`, `max_steps: usize` (`1..=1_000_000`) |
| `Policy` | `Stop`, or `Restart { limit: u8 }` with `limit` in `1..=16` |
| `Reject` | `Full`, `Closed`, `Limit` |
| `Report` | `revision: String`, `handler: String`, `config: Config`, `actions: Vec<Action>`, `replies: Vec<Reply>`, `state: i64`, `generation: u8` |
| `Reply` | `ticket: u32`, `sender: u8`, `generation: u8`, `outcome: Outcome` |
| `Outcome` | `Committed(i64)`, `Failed(Failure)`, `Stopped`, `Cancelled` |
| `Failure` | `Language(NormalizedStatus)`, `Steps`, `Depth`, `Rejected`, `Panicked` |

The configuration and report types derive `Debug`, `Eq`, `PartialEq`, and
`Clone`. The configuration is also `Copy`. The module keeps no global mutable state.

`run` rejects a `Config` outside these ranges with an `Error` before `body`
is called.

## Timed replies on a reusable worker

Use `serve` when the caller needs replies before it submits the next
request. The existing `run` API gives the caller manual control over steps.
Both routes use the same prepared pure handler and produce a replayable
`Report`.

```rust
use semaprax::structured_tasks::mailbox::{Config, Error, Report, Service};
use std::time::Duration;

fn conversation(service: &Service<'_>, config: Config) -> Result<Report, Error> {
    service.serve(config, |client| {
        let request = client.try_send(7, 3).expect("first slot");
        let reply = request.wait_timeout(Duration::from_millis(100));
        if reply.is_none() {
            // Poll the same ticket again. Sending another message would
            // request a second state transition.
            let _ = request.wait_timeout(Duration::from_secs(1));
        }
        client.close();
    })
}
```

- `serve` validates the configuration and starts one scoped evaluation
  thread with the interpreter's normal stack reservation. If startup
  fails, it returns `Error::WorkerStart` without invoking the client.
  The calling thread runs the callback. Scoped client threads can share
  its borrowed endpoint. There is no thread per message on this route.
- `try_send(sender, message)` returns a borrowed `Pending` with a
  `ticket()`. `try_send_batch(sender, messages)` accepts consecutive
  tickets for the entire slice or rejects it untouched. The active message
  still occupies a slot. The existing capacity and 1,024-send limits apply.
- `wait_timeout(duration)` returns a copy of the ticket's reply when
  available. Zero polls immediately. Each wake checks the remaining
  monotonic budget. A timeout returns `None` and leaves the message
  and its eventual reply intact. Waiting neither cancels nor retries work.
  The budget limits waiting for notification. Scheduling and mutex
  acquisition can delay the caller beyond that interval.
- The worker releases the queue lock during evaluation. Each invocation
  rechecks the prepared identity, signature, argument types and step
  limit. Sends accepted while a handler runs precede its `Step` in the
  receipt. That step commits or rolls back the candidate and settles
  exactly the ticket at the head. All waiters share one condition variable.
- `close` drains the queue. `cancel` refuses further sends immediately.
  A running call settles first. Stop on failure settles the suffix as
  `Stopped`, otherwise cancellation settles it as `Cancelled`. The
  callback's normal return closes the endpoint. Unwinding cancels queued
  work and joins the evaluator before the panic propagates.
- Replay checks the accepted ticket order and settlements through the
  existing manual route. It does not reproduce wakeups, timing or polling.

The [host tests](../tests/project/mailbox.rs) exercise the interpreter.
This API adds no source-language primitive, native worker ABI or Web worker.

## Ownership and scope

- The worker exists only inside `body`. `Worker` borrows the prepared handler
  and is not cloneable; `Sender` borrows the worker. Neither can outlive
  `run`, so an escaped handle is a Rust borrow error, not a runtime state.
- State is private to the worker. Senders pass `i64` values, never references,
  so no mutable alias crosses the worker boundary.
- `Worker::sender(id)` names a sender with any `u8`. Several senders may
  exist at once and may enqueue from scoped threads simultaneously.
- `step`, `close`, and `cancel` take `&mut self`. They cannot overlap each
  other or a live `Sender`, so at most one handler is ever active.

## Mailbox rules

**Ordering.** An accepted send receives the next ticket, starting at `0`, at
the moment it is enqueued. Handling is first-in, first-out by ticket. When two
threads race, the ticket order is the order in which the mailbox accepted
them, and that order is what the report records.

**Overload.** `try_send` serializes queue access with a mutex and never waits
for a free slot. It returns `Full` when `capacity`
messages are pending, `Closed` after close, cancel, or stop, and `Limit` once
1024 sends have been accepted in the run. A refused send consumes no ticket,
gets no reply, and is not recorded.

**Step.** `step` takes the oldest pending message, runs the handler on a
candidate copy of the committed state, and settles that message. It returns
`false` without effect when nothing is pending. There is no preemption: a
handler runs to completion or to a bounded failure.

**Close.** `close` refuses new sends and leaves pending messages to drain.

**Cancel.** `cancel` refuses new sends and settles every pending message as
`Cancelled` in ticket order. No handler is running when it is called, so it
interrupts nothing.

**End of scope.** When `body` returns, the worker closes and then steps until
the mailbox is empty or the worker stops. No handler runs after `run` returns.

**Replies.** The report owns all replies. Each accepted ticket has exactly one
`Reply`, in ticket order; no ticket is left pending and none settles twice.
`Committed(v)` carries the newly published state.

## Failure, stop, and restart

A handler invocation fails when the language reports a failure
(`Language`), when it exceeds `max_steps` (`Steps`) or the interpreter depth
bound (`Depth`), when the retained call is refused (`Rejected`), or when the
host interpreter unwinds (`Panicked`). On any failure:

1. the candidate state is discarded and the last committed state is restored,
   so a failure mid-update publishes nothing;
2. the interrupted message settles as `Failed(..)` and is never retried; and
3. the policy decides what happens next.

Under `Restart { limit }`, while fewer than `limit` restarts have been used,
the generation increments once and the queued messages survive in order.
Otherwise, and always under `Stop`, the worker stops: every pending message
settles as `Stopped`, later sends return `Closed`, and `step` returns `false`.

`Reply::generation` is the generation in which the message settled, and
`Report::generation` is the final one. Because one handler runs at a time and
a failed invocation publishes nothing, a restarted worker cannot receive a
reply produced by an earlier generation.

Handlers are pure, so a run has no external effect with an uncertain outcome
to repeat. The rule that a failed message is never retried holds regardless.

## Report and replay

`Report::actions` records, in order, only what changed the worker: accepted
sends, steps that handled a message, and a `close` or `cancel` that changed
the worker's status. Refused sends, empty steps, redundant close or cancel
calls, and the automatic drain at the end of scope are not recorded.

`Service::replay(&report)` starts a fresh worker from `report.config`, applies
the recorded actions sequentially, performs the same end-of-scope drain, and
compares the revision, handler, config, actions, replies, final state, and
generation with the report. Any difference, including a report altered so
that it no longer matches execution or a report from another revision, is an
`Error`. Replay uses the recorded ticket order without recreating the sender
threads. Manual replay uses the ordinary retained-call evaluation thread for each call.

Replay shows that a report is consistent with this handler on this revision.
It does not authenticate the report: a fabricated but self-consistent report
replays successfully. A report carries no authority.

## Example

```rust
use semaprax::structured_tasks::mailbox::*;

use semaprax::project::ProjectRevision;

fn serve(revision: &ProjectRevision) -> Result<Report, Error> {
    let service = Service::prepare(revision, "counter.update", Target::Interpreter)
        .expect("counter.update is an admitted handler");
    let config = Config {
        initial: 0,
        capacity: 2,
        policy: Policy::Restart { limit: 1 },
        max_steps: 10_000,
    };
    let report = service.run(config, |worker| {
        std::thread::scope(|scope| {
            let left = worker.sender(0);
            let right = worker.sender(1);
            scope.spawn(move || left.try_send(5).unwrap());
            scope.spawn(move || right.try_send(7).unwrap());
        });
        // Capacity is 2 and nothing has been handled yet.
        assert_eq!(worker.sender(0).try_send(9), Err(Reject::Full));
        assert!(worker.step());
        assert_eq!(worker.sender(0).try_send(9), Ok(2));
        // Returning closes the mailbox and drains tickets 1 and 2.
    })?;
    assert_eq!(report.replies.len(), 3);
    service.replay(&report)?;
    Ok(report)
}
```

## Limits

- Recovery is in memory only. A restart restores the last committed state held
  by the running worker; it is not a checkpoint. Process abort, power loss, or
  a panic outside a handler loses state, pending messages, and the report.
- This is not durable delivery. An accepted message is handled at most once
  and may settle as `Failed`, `Stopped`, or `Cancelled`. There is no
  persistence, redelivery, deduplication across runs, or acknowledgement to a
  remote party.
- Messages, state, and replies are single `i64` values. There are no typed
  records, owned payloads, timers, priorities, or blocking sends.
- Cancellation is cooperative at message boundaries. A running handler is
  bounded by `max_steps`, not preempted. `Panicked` requires panic unwinding.
- Only `Target::Interpreter` executes. Replay and execution are compared on
  that target; native and Web parity is not claimed.
- A run accepts at most 1024 messages and holds at most 64 pending.

## Focused checks

The [Project fixture](../tests/project/mailbox.rs) appends decimal digits,
so each committed state records the order of the preceding messages.
Two senders race for eight slots. A separate case fails after computing
a candidate, restarts from the last commit and then exhausts the restart
budget. The suite also checks preconditions, postconditions, step and depth
limits, shutdown, modified reports, source drift and target refusals.

Run `cargo test --locked -p semaprax --test project -- mailbox:: --test-threads=1`.
The [sender escape example](../src/structured_tasks/mailbox.rs) fails Rust
compilation with E0521. Sending inside the closure compiles.
