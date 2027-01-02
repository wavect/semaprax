# Structured Tasks Runtime v1

Audience: maintainers, host integrators, and compiler contributors.

Status: implemented Rust host runtime with invocation-owned HTTPS work;
**HOSTED GREEN** under the [v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
The [scoped pair](SCOPED-PAIR-V1.md) has a separate source and native
execution contract. General task syntax and scheduling remain open.

`semaprax::structured_tasks::task_scope` runs user closures in a lexical
scoped-thread lifetime. It admits at most 64 tasks, rejects empty, NUL-bearing,
or duplicate stable IDs, starts workers in canonical identity order, shares
one cancellation token, and joins all workers before return. Scoped threads
allow non-`'static` borrows without letting them escape.

## Starting a scope

Registration completes before launch. The coordinator starts threads in
stable ID order and holds each one at a shared gate. Only a successful last
start releases the task bodies. A denied start returns
`TaskRuntimeError::Start(id)` for that task. It aborts the gate, drops
unstarted captures and joins all started threads. No body runs or publishes a
result. An unwinding coordinator also aborts the gate before the scope joins.
As with other Rust destructors, capture cleanup must return without panicking
or waiting for task bodies.

Cancellation before a successful launch still lets bodies observe a set
token. Registration failure skips launch entirely.

The first failed result in canonical report order is sticky. Semantic,
nonzero-physical, cancellation, and panic outcomes trigger cancellation;
siblings may observe it through `is_cancelled` or `cancellation_point`, but all
started work drains. Reports are canonical regardless of completion order.

An unwinding worker signals cancellation before the parent joins it. A
waiting sibling can therefore observe cancellation even when its ID comes
first in join order. Join records the panic as `Panicked`. If a cancelled
sibling sorts first, its `Cancelled` outcome remains the canonical first
failure. This guarantee requires panic unwinding. It cannot recover from a
process abort or interrupt a sibling that never checks its token.

`TaskScope::spawn_https_get` moves one explicit `NetworkProvider` into a
lexical task and returns its bytes through an `HttpsTaskOutput` slot. Callers
inspect that slot only after `task_scope` returns. The provider settles exactly
once before publication on success and HTTP failure, and also settles on
pre-start cancellation, provider panic, invalid deadline, or rejected task
registration. A failed launch also settles every moved provider exactly once
without entering transport. HTTP failures remain typed in the output slot and project their
exact nonzero `semaprax.http.v1` code into the task report.

HTTPS deadlines are caller-selected in `1ns..=30s`. Cancellation is checked
before entering transport. Once blocking TLS/HTTP work starts it drains, in
accord with the scoped-task model; if it completes after the deadline, its
response is discarded and the task reports `DeadlineExceeded`. This is a
bounded blocking host integration, not preemptive cancellation or an async
executor.

This is the real-execution foundation corresponding to [Deterministic Scoped
Task Model v1](SCOPED-TASKS-V1.md). It does not yet expose SEMAPRAX syntax,
HIR/Graph task nodes, `Sendable`/`Shareable` analysis, dependency scheduling,
schedule replay, async I/O, or native/Wasm task lowering.

## Transforming disjoint byte ranges from Rust

[`ByteTransform`](../src/structured_tasks/ranges.rs) consumes a Rust
`Vec<u8>` and gives scoped workers exclusive slices of its allocation.
The [example](../benchmarks/byte-transforms-v1/README.md) uppercases
alternating letters in the first half and adds the absolute index modulo
256 to bytes in the second half.

1. Pass a resolved program and up to 64 `Region` entries to `prepare`.
   Every half-open interval must be nonempty and within `0..65536`.
   Adjacent regions and repeated IDs are allowed. Duplicates and overlaps
   fail with `SPX-H010`. Each distinct explicit ID selects a pure
   `fn(usize, u8) -> u8` through retained-call admission. The whole
   reachable function set must be free of effects and suspension.
2. Choose 1 to 4 workers and 1 to 1,000,000 interpreter steps per byte.
   Call `apply` with that configuration, an owned vector of at most 65,536
   bytes and a cancellation token. Configuration, length and the last
   claimed offset are checked in that order before cancellation. Empty
   plans leave every byte untouched and start no workers.
3. Each worker receives whole regions and evaluates one absolute index and
   byte at a time, in ascending address order. Gaps stay untouched. There
   is no payload copy and the callback has no access to the Rust pointer.
   A single region uses a single worker. On success the original vector
   comes back with the same address and capacity.

A start failure aborts all workers before any callback. During execution,
workers check cancellation between bytes. After joining, cancellation takes
precedence over an escaped worker panic, then the lowest failed byte index
wins. A later failure cannot suppress work below it. A failed call drops the
vector, including partial edits. These rules apply to this Rust adapter and
its scoped interpreter workers. General mutable source loans and native or
WebAssembly dispatch of these callbacks remain outside this API.

## Focused evidence

```sh
cargo test --locked --lib structured_tasks::tests:: structured_tasks::ranges::engine::tests::
cargo test --locked --test language printing_web::byte_transforms::
```

The hosted v0.4.0 baseline covers the original scoped runtime and HTTPS
settlement corpus. Atomic startup and range transforms have local evidence. Historical local observations remain witnesses of their original runs;
they do not turn the Rust host integration into language-level tasks or a new
backend execution model.
