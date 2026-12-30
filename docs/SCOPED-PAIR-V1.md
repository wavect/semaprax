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
one by-value `i64` parameter and an `i64` result. Preconditions,
postconditions and expression bodies can use scalar names and literals,
operators, conditionals and blocks without statements. A body can also be
a [bounded fold](#bounded-countdown-folds). Both forms exclude recursion,
nested calls, capture of an owner, suspension and access to host
capabilities. `SPX-P198` rejects unsupported shapes.
Ordinary type, ownership and contract checks still apply. A local function
named `parallel` or a function imported as `parallel` keeps its ordinary
call meaning. An imported call resolves to the declared persistent ID.

The parser introduces a compiler record with the reserved name
`SpxScopedPair`. Its identity is `<module>.scoped_pair` and its two `i64`
field identities end in `.left` and `.right`. The graph retains that record
construction and both calls in source order. Formatting hides the declaration
and restores the call spelling. The interpreter and Web evaluate the record
fields in order and stop on the first failure. No task handle can escape.

## Bounded countdown folds

A worker may update a private integer accumulator a fixed number of
times. For example, each call here adds two, one and zero to its seed.

```spx
module folds;

@id("folds.sum")
fn sum(seed: i64) -> i64 {
    let mut acc = seed;
    let mut count = 3;
    while count > 0 {
        count = count - 1;
        acc = acc + count;
    }
    acc
}

@id("folds.main")
fn main() -> i64 {
    let (a, b) = parallel(sum(2), sum(4));
    a * 10 + b
}
```

The result is 57. Both declarations are mutable `i64` locals. Give them
distinct names different from the parameter. Either declaration can come
first. Initialize one directly from the parameter and the other from a
literal between 0 and 16,777,216 inclusive. This limit bounds the number
of iterations a caller can wait for when the other worker has failed.
It makes no guarantee about wall time or available interpreter fuel.

The only remaining statement is a loop testing the counter against zero
with `>`. Subtract one from the counter first. Then assign the accumulator
using the same scalar expressions as a statement-free worker, with the
two locals and the original parameter in scope. The loop's discarded tail
must be zero, which is also the default when omitted. Return the accumulator
directly. A zero count returns the seed. A variable trip count, a second
loop, an extra assignment or a call in the update is outside this profile.

The parser checks this shape before constructing the pair. The native
emitter checks the resolved bindings, effects, cleanup, loans, operands
and loop structure again. A target that fails that second check cannot
run on a worker. The usual [while semantics](WHILE-LOOPS-V1.md) and
ordered failure rules apply, including when both children fail.
Each child independently checks whether it can use the native
[affine shortcut](BEND2-REVIEW.md#specializing-the-same-two-folds).
One child can finish directly while the other takes the signed loop
and reports an arithmetic failure.

## Binding both results

To keep the names of two serial results, write
`let (a, b) = parallel(twice(n), next(1));` and use `a * 10 + b`.
This spelling accepts exactly two immutable names in a flat, untyped
`let`. It excludes skips (`_`), nested patterns and reassignment.
A function declared or imported as `parallel` follows the ordinary
[tuple rules](TUPLES-V1.md) for its own return type.

The parser lowers the pair to one evaluation in a fresh local and binds `a` to its
`.left` and `b` to its `.right`. Canonical formatting keeps the short binding
when it can reproduce those same locals in order. For example, the
[pricing input](../benchmarks/bend2-law-v1/fixtures/pair-binding-v1/bound.spx)
retains `let (goods, fee) = parallel(net(cents), tax(cents));`.
An explicitly written temporary and projections stay explicit.

The compact projection requires the parser's binding marker and the
ordered projections, expected temporary name and matching spans. It checks the entire module
for uses of the temporary namespace and for other hidden bindings. It
covers at most 32 ordinary local functions with `i64` signatures, scalar
expressions less than 32 levels deep, and immutable, untyped bindings at
function scope. The pair must be the only record. Imports, other generated
forms, a conflicting name even in a later function, or an edit exposing a
temporary keep the expanded source. Comments on one binding stay with that
statement. Both projections keep the same checked operations. As elsewhere,
the graph revision includes canonical bytes, so formatting a compact input
can change its revision relative to an older compiler.

The projections preserve the same record and field identities, argument checks, failure order
and dispatch conditions as an explicit pair. The
[pricing examples](../benchmarks/bend2-law-v1/fixtures/pair-binding-v1/)
show the same serial calculation and three parallel spellings. Only
the bindings need to change when both result names are retained.

## Native execution

The native emitter independently checks the resolved targets, argument
reads and scalar bodies before using a worker. The ordinary calculation
(`Legacy`), `StdoutTranscript` and `SourceCommand` profiles can overlap calls
on Unix and macOS. The compiler links these units with `-pthread`. A caller
with a native owned-bytes cleanup plan uses ordinary record lowering.
Other profiles, metered artifacts, attached traces, non-POSIX builds,
contexts over 16 KiB and failed worker creation run sequentially. The
context size check bounds worker stack use for profiles with inline tables.

Inputs are copied before dispatch. The caller runs the left call. For
each dispatched right call the worker initializes a fresh child context
and status arena, copying the current job's invocation nonce and incoming
call depth. It receives no imports, capabilities, trace or target state.
Both calls run their usual checked entry, contracts and arithmetic.

The caller waits for every dispatched right call to finish, even on a
left failure, before selecting status or releasing the stack job. A left
failure wins. Otherwise a right failure is copied into the parent arena
with its domain and diagnostic detail. Neither call is replayed. Only two
successful calls publish a pair.

### Worker lifetime

Only standalone, unmetered POSIX `Legacy` programs with an approved
native pair add a private scope pointer to the invocation context
([#3502](https://github.com/wavect/semaprax/issues/3502)). Other context
layouts stay unchanged. The canonical-zero check requires a `NULL` pointer.
The wrapper binds it to a stack scope for one invocation and restores it
to `NULL` before returning on success or failure. Worker child contexts
never inherit the binding.

Dispatch can reuse a worker only when the scope names the exact calling
context as its owner. All dispatch guards above still apply, including
the 16 KiB limit on the complete context.

- An untaken pair starts nothing. The first eligible pair attempts to
  create a fresh thread and joins it within that pair. If creation fails,
  the pair runs serially.
- The second eligible pair attempts to start one reusable worker, even
  if the first creation failed. If startup fails, this pair and all
  remaining pairs in the scope run serially.
- A mutex and condition signaling coordinate the second and subsequent
  eligible right calls. At most one job is outstanding. Each pair waits
  for its own job. The wrapper stops and joins the reusable thread before
  publishing the entry result or reporting failure.

An invocation therefore starts at most two threads, with at most one
live at a time. Synchronization or join failure after startup is a fatal
runtime invariant violation because a worker could still reference stack
storage. Other eligible profiles and callers without a matching scope
retain a fresh thread and join per eligible pair, with serial fallback
on creation failure.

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

### Reachable and taken pairs

[Bend #2382](https://github.com/bendlang/bend/issues/2382) and
[PR #2406](https://github.com/bendlang/bend/pull/2406) motivate a smaller
dispatch check. `reachable_pair_dispatches_only_on_taken_iterations` runs one
generated native loop with twelve runtime input combinations. Starting at 1,
it computes `(31 * acc + n) % 4294967296` for `n` from 32 down to 1.
The largest intermediate fits in checked `i64`. A Rust oracle uses wrapping
32-bit arithmetic and always adds the unsplit summand.

The loop splits the summand into two halves either never, once at 17, or
on all 32 iterations. Both the serial and scoped branches must enter each
leaf exactly that many times. The serial branch must launch no worker.
Without a bound scope the scoped branch must attempt and join one worker
per split. With successful startup in the standalone `Legacy` scope, 0, 1
and 32 splits require 0, 1 and 2 thread creations and joins respectively,
with 0, 1 and 32 right jobs. When only the second creation fails, the
first right call runs on a worker and every subsequent right call runs
on the entry thread. No path may leave a worker live. This
Unix and Clang regression measures dispatch counts only. It establishes
no timing comparison, native checked-`u32` admission, or result for a
particular Bend build.

### Repeated pair timing

These timings cover the earlier thread-local scope binding from
[#3501](https://github.com/wavect/semaprax/issues/3501) at `39a7b7ff0`.
All 15 focused `printing_web::scoped_pair` cases passed on macOS arm64.
The failure probe checked that the third right call used
the second worker again. Both a right-only contract failure and competing
failures drained all three right jobs and joined both threads before the
entry reported the selected diagnostic.

The [timing driver](../benchmarks/bend2-law-v1/standalone_pair.py) reads
the exact pair programs from [the earlier Bend comparison](BEND2-REVIEW.md).
Each schedule uses one native binary for both paths. The harness switches
the entry's scope binding before timing, retains context creation, dispatch
and settlement, and checks all 16 results after each batch. Each arm ran
one warmup and eight measured batches in alternating order. The
[receipt](../benchmarks/bend2-law-v1/evidence/standalone-pair-v1.json)
records elapsed nanoseconds for each batch, compiler and generated file
identities, and Clang flags.

| Splits per invocation | Fresh worker each time, median µs | Standalone scope, median µs |
| --- | ---: | ---: |
| 1 | 16.063 | 16.094 |
| 32 | 395.063 | 137.688 |

The 32-split median fell 65%. The single-split ranges overlapped.
These local measurements exclude process startup and output. They compare
two SEMAPRAX dispatch paths on small, fixed inputs. They do not measure
a new Bend run or establish a speedup over serial evaluation.

To repeat with a trusted local compiler, Clang on PATH and an empty
scratch directory, run the following from the repository root.

```sh
python3 -IB benchmarks/bend2-law-v1/standalone_pair.py \
  --scratch "$SCRATCH" --semaprax "$SPX" --revision "$BUILD_REVISION"
```

### Invocation context measurements

At `e740d1b88`, all 15 focused pair cases passed on macOS arm64. The
dispatch probe rejected a non-null scope in an otherwise zero context,
checked that each worker child had a null scope, and ran the unbound
control with one fresh worker per split. Both pair executables fell from
52,776 to 36,104 bytes. The [fresh-process comparison](BEND2-REVIEW.md#standalone-pair-entry-29-december-2026)
includes the same Bend inputs and the previous SEMAPRAX executables.
