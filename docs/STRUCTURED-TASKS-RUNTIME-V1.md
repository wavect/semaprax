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
registration. HTTP failures remain typed in the output slot and project their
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

Focused evidence:

```sh
cargo test --locked --lib structured_tasks::tests::
```

The implemented scoped-runtime and HTTPS-settlement release corpus is hosted
green. Historical local observations remain witnesses of their original runs;
they do not turn the Rust host integration into language-level tasks or a new
backend execution model.
