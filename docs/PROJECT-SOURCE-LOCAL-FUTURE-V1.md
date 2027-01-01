# Project Source Local Future v1

Audience: Project and Rust SDK implementers.

Status: implemented for the bounded interpreter-backed RI-09 Project profile
and generated Rust module. Ordinary native and Core Wasm `yield` emission
remains refused.

## Selection and authority

An extensible `semaprax.manifest.v1` Project may select
`profile = "source-local-future.v1"` with exactly one
`rust_async = ["stable.id"]`. The selector is separate from Web exports. A
Project may also carry bounded Web export identities for a separately selected,
held native-Rust SDK package; those identities do not make this profile a Web
emitter or change the selected Future signature.
The Phase-A Project loader links the entry and selected declaration, validates
the checked HIR, derives the compiler-owned source effect signature, and
admits only one direct `i64` request and answer, one `i64` input, and one
`i64` result. Other source shapes fail before a host Future exists. The
canonical manifest and source bytes remain part of the Project revision;
neither a caller-provided digest nor a Rust closure can select another source
declaration.

`with_authenticated_project` holds the manifest and sources through the
operation and performs its final held-input recheck before releasing a
retained `Arc<ProjectRevision>`. `SourceLocalFuture::prepare_revision` accepts
only that Phase-A profile, replays its retained signature against the exact
linked program, then evaluates the pure source prefix. The caller explicitly
supplies the host Future and executor. The runtime retains the immutable
revision until the Future is dropped or settles; it does not retain a file
handle or grant new network authority. The constructor accepts a retained
revision; it does not itself acquire held files or prove filesystem provenance.
The focused gate obtains that revision through the authenticated route.

The host Future is local and `'static`; it is pinned on first poll and cannot
be moved to another thread through this adapter. The checked interpreter
resumes once with the exact state, binding, arguments and request. Handler
error, panic, language failure and fuel exhaustion remain distinct. Dropping
the Future discards its local pending work and does not reverse a request a
server may already have received. Nothing live is serialized into a durable
source checkpoint or journal.

This profile has no Web, npm, or ordinary native emitter. The Project lock
records the profile and exact Project revision; no public interface descriptor
or published Rust SDK package is claimed. The Project can render an inert Rust
module whose constants pin the exact Project revision, selected source
function, and compiler-owned suspension plan. Its one-shot registration checks
those facts against a retained admitted revision before accepting a Rust
callback. Only the returned `SourceLocalFuture` calls that callback, on first
poll. The caller separately stages and compiles the generated module and
supplies the executor and any network authority. This binds the source `yield`
to an imported Rust Future at the generated Rust boundary; it does not add an
authored `import rust fn` syntax, a general RI-08 retained callback, or a
package publication route.

## Chain checked calls from Rust

The same generated module provides `run_workflow` for the scalar
`source-local-future.v1` profile (#4148). One immutable Project revision
selects one checked function. Its result seeds the next invocation.
The source still has one suspension per invocation. Indexed Rust exports,
arbitrary multiple yields in one function, durable checkpoints and native
or Web emission are outside this adapter.

```rust
let grant = sdk::Grant::new(7).unwrap();
let workflow = sdk::run_workflow(
    revision, grant.clone(), 7, 41, 4, 10_000,
    |request| async move { Ok::<i64, ()>(request + 1) },
    std::future::pending::<sdk::Stop>(),
).unwrap();
let result = workflow.await.unwrap();
```

For the [test Project](../tests/project/source_local_future.rs), each
invocation yields `seed + 1` and returns the answer plus the seed. The
requests above are 42, 85, 171 and 343. The result is 686. The grant is an
in-memory revocation handle. The Rust callback supplies the actual provider
authority. Keep its grant and expected generation with the trusted provider.
A generation number alone cannot revoke another handle. Call `revoke()`
on the old grant before replacing that provider.

The generated function checks the exact revision, function and plan before
evaluating the first pure prefix. Zero generations, stale or revoked grants,
stage counts outside 1 through 32 and invalid fuel are refused before any
provider starts. Each stage has its own interpreter fuel limit. One live
workflow owns the exact stage, seed, suspension binding, grant, handler and
pending future. Each call transfers an owned i64 request and answer by value.
There is no serialized payload or buffer copy at this interface. The live
state retains an Arc, a boxed stop future, and at most one boxed provider
future. Interpreter replay and Rust allocations still cost time and memory.

The host supplies an executor and a stop future. Resolve it with
`Stop::TimedOut` for a deadline or `Stop::Cancelled` for cancellation.
The adapter starts no timer, task or thread. A local executor can keep
`Rc` captures. Transfer requires Rust's `Send` bounds on retained state
and a sending executor must also accept the output. The original
`SourceLocalFuture` remains thread-local.

- Every poll observes revocation and registers the latest caller waker.
  Revocation wakes every registered workflow outside the grant lock.
  The stop future is polled before the provider, so an already-ready stop
  wins. The handler is called at most once per stage. A completed stage
  wakes the caller for the next stage.
- A grant revoked during a provider poll prevents resuming with that answer.
  A typed host error, checked failure or caught unwind ends the chain.
  Unwinding from handler creation or polling yields `Failure::Panicked`.
  Process aborts and panicking destructors are outside this guarantee.
- Dropping a pending workflow releases its local state and waker. Neither
  dropping nor revocation undoes an external action. A blocking callback
  or a long checked prefix cannot be preempted. Subsequent polls after
  settlement return `Failure::Settled`.

### Local workload and reproduction

The [independent Rust consumer](../tests/project/source_local_future/workflow_consumer.rs.in)
used a single-thread executor and two worker threads that each polled the
same workflow four times. It checked cancellation at every suspension,
late wakes, panic, stale revision, resource release and a local-only
capture. A separate compilation rejected moving that capture across threads.
In a macOS arm64 debug run, median elapsed time over 101 alternating samples
of four ready stages was 5.423 ms for the workflow and 5.459 ms for four
manual registrations. The example workflow occupied 160 inline bytes,
excluding heap storage. This observation establishes no general speedup.

Run the following with a checkout-private target directory and an absolute
`RUSTC` path. Use the same profile and feature flags for the Project harness
and its library. The second step reuses that exact build.

```sh
cargo test --locked --offline -p semaprax --test project --message-format=json-render-diagnostics -- source_local_future::workflow:: authenticated_project_selected_async_export_awaits_host_future_and_refuses_drift --test-threads=1 > "$WORK/events"
grep '^{"reason":"compiler-artifact"' "$WORK/events" > "$WORK/artifacts"
export SEMAPRAX_WORKFLOW_RLIB=$(jq -r 'select(.target.name=="semaprax" and (.target.kind|index("lib"))) | .filenames[]|select(endswith(".rlib"))' "$WORK/artifacts")
project=$(jq -r 'select(.target.name=="project" and .executable!=null)|.executable' "$WORK/artifacts")
"$project" --ignored source_local_future::workflow_sdk::generated_workflow_consumer_and_local_only_rejection --test-threads=1 --nocapture
```

## Focused gate

The `project::source_local_future::authenticated_project_selected_async_export_awaits_host_future_and_refuses_drift`
selector opens a real held-input Project, retains its admitted revision,
awaits a caller-owned Rust Future through the source interpreter, and checks
the source result. It also refuses Web/npm emission, wrong selected identity,
and source mutation before held-input release. This is a local interpreter
gate, not a reqwest or generated SDK gate.

The opt-in ignored
`project::source_local_future::selected_project_future_awaits_locked_reqwest_and_cancel_does_not_undo_request`
selector takes the same held Project route, then invokes a real local HTTP
server through locked `reqwest` under a caller-created Tokio current-thread
runtime. The server returns `43` for the source request `42`; only the checked
source continuation can produce the asserted result `84`. A second request is
observed by the server before its local task is aborted. The server checks
that no third request arrives. The `tokio` dependency is test-only; the core
library still has no executor or startup path. This gate does not itself
exercise the generated module or turn a source `yield` into an authored
`import rust fn` declaration.

The opt-in ignored
`project::source_local_future::generated_project_future_module_registers_source_import_and_refuses_stale_project`
selector renders the module inside an authenticated held Project request,
stages it in a separate locked offline Rust consumer, compiles and executes
the exact generated bytes, and awaits a checked source result. Reusing the
same compiled module after a source change refuses registration before the
host callback starts. This is local generated-module execution; publication
and an authored native Rust import declaration remain outside its claim.
