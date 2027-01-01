# Scoped HTTP tasks

[The example](../examples/task-http.spx) declares two independent requests.
Each task calls a zero-argument, monomorphic function returning `bool`.
The entire scope uses `network.http`. A child may also require
[`network.http.recorded`](DETERMINISTIC-PROVIDERS-V1.md).

```spx
@id("io.batch")
fn batch() -> bool
    uses { network.http }
{
    tasks {
        let a = fast();
        let b = slow();
        join a
    }
}
```

The parser's ordinary task limits apply. An HTTP scope cannot contain pure
tasks or tasks that read a sibling (`SPX-T398`). Ordinary capability and
effect propagation still apply. The HIR validator rechecks the shape
(`SPX-H006`). Graph facts retain the source-order reference schedule.
These calls never qualify for native pure worker dispatch.

## Opting into concurrent requests

The Rust host explicitly chooses `structured_tasks::io::Batch`. This is a
separate interpreter adapter. The ordinary language call keeps the serial
schedule. The host opts into dispatch of independent effects, including
the possibility of later requests starting before an earlier call fails.
Use this only when every request is independently authorized to run.

```rust
use semaprax::structured_tasks::io::{Batch, Cancellation, Child, Grant, Limits, Source};
use std::time::Duration;

let batch = Batch::prepare(&program, "io.batch").unwrap();
let limits = Limits {
    workers: 2, max_calls: 2, max_bytes: 256, max_steps: 100_000,
    timeout: Duration::from_secs(2), recorded_only: true,
};
let grants = ["fast", "slow"].map(|name| Grant {
    id: format!("io.{name}"), url: format!("https://example.test/{name}"), max: 128,
});
let children = grants.iter().map(|grant| Child {
    id: grant.id.clone(), url: grant.url.clone(), max: 128,
    source: Source::Recorded(Ok(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec())),
}).collect();
let report = batch.run(&limits, &grants, children, &Cancellation::new());
assert_eq!(report.joined, Ok(true));
```

Here `program` is the resolved example. Preparation checks explicit distinct
child identities and a wrapper consisting only of this scope. It rejects
a wrapper whose contracts or other work would be skipped (`SPX-H011`).
Each child executes its actual checked function and contracts through
`hosted_interpreter::execute_network_command`. This adapter has no native
or Web implementation.

## Authority and resource limits

- Supply one child per declaration in source order. The parent grants an
  exact child identity, canonical HTTPS URL and reply limit. No implicit
  credentials, redirects, POST, streams, or cross-child provider access.
  An unapproved child settles without dispatch or a reservation. The
  adapter independently checks the URL and maximum requested by the
  program before invoking transport. A second GET is refused.
- Set one monotonic timeout over admission, waiting, evaluation and
  transport, greater than zero and at most 30 seconds. Set 1 to 4 workers,
  1 to 32 call slots, 1 to 1,048,576 aggregate reply bytes, and 1 to
  1,000,000 interpreter steps per child. A child reserves a slot and its
  full reply bound of 1 to 65,536 bytes before dispatch. Reservations
  are never recycled. A partial worker launch leaves the queue to the
  started workers. If none start, unstarted requests settle with `Start`.
- Reports count actual provider calls and bytes returned to the adapter,
  including an oversized reply that the adapter discards. Reservations
  still cover failed operations. The trusted transport must enforce the
  bound while reading. Wire overhead and a malicious provider's own
  allocations are outside these counters.
- Recorded-only mode or a recorded module permit rejects live providers.
  A recorded error or missing authorization cannot switch to live I/O.
  No operation is retried or rolled back.

## Cancellation and settlement

A caller retaining a clone of the token can cancel the batch. Workers check
it and the common deadline before pending work, before transport and on
return. The transport receives a read-only context. It must bound connects,
writes and reads by the time remaining, observe cancellation while waiting
and release its resources in `settle`. It must authenticate TLS and enforce
its own destination policy. No default live client or wall-clock permission
is given to the program.

The runtime settles every supplied source once, even on invalid registration,
timeout, rejection or an unwinding panic. A cleanup panic cannot replace a
selected failure. Independent siblings may finish after a refusal. All workers
join before publication. The first failing declaration selects the failure.
Only if all children succeeded and the context still permits publication
does the joined Boolean become available. One non-cooperative transport or
settlement can delay return indefinitely. Cancellation cannot undo an
external request.

The [focused tests](../tests/language/printing_web/http_tasks.rs) include
a loopback transport with two preconnected TCP sockets. A peer withholds
the fast reply until both requests arrive. The test cancels while the other
peer stalls and measures through both EOFs. This checks local overlap and
release. It does not exercise TLS, a public origin or a deployed service.
