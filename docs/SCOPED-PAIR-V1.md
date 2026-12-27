# Scoped pair v1

Status: Implemented for two independent scalar calls within the limits below.

Audience: Language users and compiler contributors.

Issue [#3078](https://github.com/wavect/semaprax/issues/3078) covers two
independent calls in one expression. The focused gate is
`language::printing_web::scoped_pair`. The order, failure, graph and
refusal cases passed at `057a62a95`. The repaired native rendezvous case
passed on macOS at `ef3751cca`.

```spx
module app.main;

@id("double")
fn twice(x: i64) -> i64 { x * 2 }

@id("step")
fn next(x: i64) -> i64
    requires x > 0
    ensures result > x
{ x + 1 }

@id("main")
fn main() -> i64 {
    let n = 2;
    let pair = parallel(twice(n), next(1));
    pair.left * 10 + pair.right
}
```

The result is 42. Each argument is a literal or a variable read by value.
Each target is an ordinary local, monomorphic, effect-free function with
one by-value `i64` parameter and an `i64` result. The body and any
preconditions and postconditions can use scalar names and literals,
operators, conditionals and blocks without statements. This excludes
recursion, loops, nested calls, mutation, capture of an owner, suspension
and access to host capabilities. `SPX-P198` rejects unsupported shapes.
Ordinary type, ownership and contract checks still apply. A local function
named `parallel` or a function imported as `parallel` keeps its ordinary
call meaning. An imported call resolves to the declared persistent ID.

The parser introduces a compiler record with the reserved name
`SpxScopedPair`. Its identity is `<module>.scoped_pair` and its two `i64`
field identities end in `.left` and `.right`. The graph retains that record
construction and both calls in source order. Formatting hides the declaration
and restores the call spelling. The interpreter and Web evaluate the record
fields in order and stop on the first failure. No task handle can escape.

## Native execution

The native emitter independently checks the resolved targets, argument
reads and scalar bodies before using a worker. The ordinary calculation
(`Legacy`), `StdoutTranscript` and `SourceCommand` profiles can overlap calls
on Unix and macOS. The compiler links these units with `-pthread`. A caller
with a native owned-bytes cleanup plan uses ordinary record lowering.
Other profiles, metered artifacts, attached traces, non-POSIX builds,
contexts over 16 KiB and failed worker creation run sequentially. The
context size check bounds worker stack use for profiles with inline tables.

Inputs are copied before dispatch. The caller runs the left call and a
single joinable thread runs the right call with its own status storage
and the incoming call depth. It receives no imports, capabilities, trace
or target state. Both calls run their usual checked entry, contracts and
arithmetic. The parent joins even on a left failure. A left failure wins.
Otherwise a right failure is copied into the parent arena with its domain
and diagnostic detail. Neither call is replayed. Only two successful calls
publish a pair. A failed join on the privately owned thread is a runtime
invariant violation, since returning would expose expired stack storage.

This follows the [scoped task model](SCOPED-TASKS-V1.md) rule for draining
started siblings and selecting a sticky failure. The [Rust host runtime](STRUCTURED-TASKS-RUNTIME-V1.md)
and its cancellation token remain separate. The source feature provides
neither general spawning nor a speedup guarantee.

## Focused evidence

The Unix regression puts an atomic rendezvous inside both generated child
functions. It requires both to enter before either can finish and checks
worker settlement before return on success and competing failures. It
requires Clang. Other cases compare interpreter, native and Web results
and diagnostics, check format and graph round trips, and reject unsafe
shapes. Native and Web checks require Clang and Node respectively.

The worker exhaustion regression runs the same native code with the
worker guard disabled, with creation forced to return `EAGAIN`, and with
ordinary pthread calls. In two successive successful pairs it requires
two attempts and two joins on the worker path, two attempts and no joins
on exhaustion, and no attempts with the guard disabled. Both children
must enter exactly once per successful pair. On a left failure only an
already dispatched right child runs. All three paths must agree on the
exit status and exact diagnostic. These counts do not measure scheduling
latency or imply that a small pair benefits from dispatch.
