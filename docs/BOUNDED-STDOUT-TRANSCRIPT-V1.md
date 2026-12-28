# Bounded Stdout Transcript v1

Audience: language users, tool authors, and compiler contributors.

Status: implemented bounded transcript profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
Broader runtime and product-completion requirements remain separate.

## Objective

This tranche adds the first checked-language output operation without granting
ambient stdio authority or exposing partial host effects during semantic
execution. Source uses the existing capability syntax:

```semaprax
permit { process.stdout.write }

@id("example.emit")
fn emit(value: borrow Slice<u8>) -> usize
    uses { process.stdout.write }
{
    stdout_write(value)
}
```

`stdout_write` is compiler-owned with stable identity
`core.host.stdout-write` and exact signature
`(value: borrow Slice<u8>) -> usize`. The name and identity are reserved. The
call requires the exact `process.stdout.write` effect in the containing
function and module permit; ordinary `SPX-E101`/`SPX-E102` propagation remains
authoritative. A single file that leaves the effect out of either place has
it written by the parser, as [`println`](PRINTLN-V1.md) describes.

## Semantic transcript

`stdout_write` appends its authenticated slice's exact bytes atomically to a
fresh semantic transcript owned by the invocation. It returns the exact
semantic `usize` length. It calls no libc stdio, WASI, JavaScript console API,
arbitrary callback, or operating-system handle.

Evaluation stages the transcript privately. It becomes observable only after
the root invocation completes successfully, including contracts, cleanup and
result publication. Semantic failure, capacity failure, an interpreter guard,
or a target invariant discards it. This success-only seal keeps interpreter,
native and Wasm behavior equivalent: a later checked failure cannot leave
externally visible partial language output.

A run of a single file on the interpreter or in native C11 is not such a
transcript any more: `semaprax run`, `run --native` and its built executable
publish each completed write at once, and earlier output stays after a failure
([When output appears](PRINTLN-V1.md#when-output-appears), which lists what keeps
the success-only seal). The policy that Graph v18 serializes is the one of this
profile and is unchanged.

After a successful invocation, a separate fixed-purpose application adapter
may physically flush one sealed transcript. A failed flush remains an adapter
failure; it cannot become checked-language success or a semantic status.

## Static admission and bounds

The complete executable closure is analyzed target-independently:

- at most one `stdout_write` executes on any call path;
- a loop condition/body may not reach `stdout_write`;
- a direct or mutual call cycle that can reach `stdout_write` is rejected; one
  that reaches only appends is admitted, because the runtime bounds them;
- the slice must be an existing unprojected `Slice<u8>` place with authenticated
  provenance;
- the transcript is at most 65,536 bytes;
- contracts, imports, callbacks, async state, and ordinary resource/aggregate
  boundaries remain closed;
- a call of a generic function is admitted. Generic functions are effect-free,
  so an instance never writes, and each one is checked against its template
  before a backend runs or emits it. A template or instance with an effect is
  `SPX-T269`; a forged instance is `SPX-H006`.

Sequential calls sum, alternatives take their maximum, and calls include the
callee summary. A single file whose `main` prints may repeat its writes: they
become the status-bearing `stdout_append` instead of `stdout_write`
([Println](PRINTLN-V1.md#repeated-writes)). An external slice always fits the
empty transcript. An owned text or an owned `Bytes` may be longer. One write of
more than 65,536 bytes ends the invocation with `semaprax.command-output.v1`
code 1: nothing is truncated or published and every live owner is released. The
interpreter returns that status as the outcome and
`spx_stdout_transcript_run_v1` returns 0 with an empty result. Invalid
source shapes or an excessive/cyclic/loop-reachable output plan use `SPX-T269`;
forged HIR fails `SPX-H006`.

## HIR, cleanup, and Graph

HIR represents the intrinsic as an ordinary call with the exact compiler-owned
callee identity, one borrowed slice argument, and a value `usize` result. The
source resolver and hostile-HIR validator independently authenticate the
signature, provenance, effect, and capacity summary.

The operation introduces no owned storage slot, finalizer or imported status.
The cleanup plan holds no exit for the over-long write; generated C runs the
existing finalizers of the owners that are live there. Existing call argument evaluation and Copy-result staging
remain left-to-right. The transcript is invocation runtime state, not a
resource leaf, callable-settlement action, or cleanup-plan authority.

Reachable stdout transcript meaning selects additive Graph v18 above v17 and
serializes the exact operation, effect, capacity summary, transcript bound, and
success-only publication policy. Programs without the operation retain their
prior Graph schema, HIR, cleanup, native, Wasm, and package bytes.

## Target behavior

- The hosted reference interpreter has a separate effect-admitting API and
  envelope carrying the sealed transcript. Existing `semaprax.interpret.v1`
  remains effect-free and byte-compatible.
- Native code receives invocation-owned fixed-capacity transcript storage
  explicitly. Generated code copies bytes after slice validation and exposes
  the transcript only on root success; it never writes a process descriptor.
- The public Wasm command profile admits only a slice rooted in one selected
  external input parameter. `stdout_write` records its authenticated scratch
  pointer and length in private guest globals; it copies into the exported
  transcript range only after target status and the canonical result carrier
  both succeed. A throwing consumer-supplied import therefore leaves the range
  zero even under raw instantiation. The generated facade additionally exposes
  bytes only after arena settlement and wipes the complete range on every
  primary or settlement failure. No stdout, WASI, console, or mutable host-sink
  import is introduced. Raw general stdout-profile Wasm emitters remain
  crate-private.

## Required evidence

Evidence must cover source/resolver/hostile-HIR parity, missing permits/effects,
forged identities/types/provenance, contract and loop rejection, direct and
mutual cycle rejection, zero/one/65,536-byte writes, sequential and branch
path accounting, failure-after-write transcript discard, cleanup replay with
live owned data, fresh and repeated invocation isolation, interpreter/native
O0/O2/Wasm-Node transcript equivalence, strict import inspection, and exact
legacy Graph/backend/package preservation.

## Nonclaims

This tranche does not add stdin, arguments, files, directories, environment,
network, stderr, arbitrary sinks, callbacks, streaming, multiple writes,
partial transcript observation, flushing during semantic execution, async,
threads, WASI, Component Model I/O, terminal behavior, encoding, line
buffering, locale, process inheritance, or physical write durability.

## Optional checked-flow refusal witnesses

Transcript-capacity refusals may include a bounded counterexample reconstructed
from the same immutable, validated capacity projection after selection. A
repeated-write witness names the first two writes of one checked flow alternative
and their actual call sites; separate alternatives are never combined as
sequential writes. A loop witness identifies the selected enclosing condition
or body and a reachable writer, including indirect calls. A cycle witness is an
actual closed chain of checked call edges, rather than a residual function that
merely depends on a cycle. Loop projections do not carry source identities, so
this help does not invent a loop source location.

Witness reconstruction is optional. Its extra operations, inline cursor,
replacing spill backing and exact UTF-8 output are paid before acquisition on
the invocation's existing budget. A bounded work/output/trace limit or inability
to fund the witness omits the help; it never changes the selected primary
code/message/span, admits source, or raises a profile limit. These are checked
counterexamples, not a runtime trace or a guarantee that a particular branch
will execute. Complete original capacity receivers remain independent test
controls. Owning qualification of the new witness implementation is pending.
