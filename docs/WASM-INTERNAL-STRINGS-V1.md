# Standalone Wasm Internal String Settlement v1

Audience: compiler contributors and runtime implementers.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

## Purpose and unchanged boundaries

This profile settles String ownership in a bounded standalone Wasm call
closure. Ordinary Wasm's value-only String imports cannot prove physical
settlement; clearing a host table on return cannot prove loop or nested-call
lifetimes. The compiler therefore lowers ownership at expression, scope, and
call exits, including failures and recognized runtime-capacity refusals.

It is additive: ordinary Wasm, Target Evidence, Project manifests v1-v10,
existing npm/Rust packages, descriptors, imports and emitted bytes remain on
their existing paths. No CLI, daemon, Project or package route selects this
profile implicitly. Its private String cells do not change resource liveness,
CleanupPlan schemas, or the resource ABI's prohibition on payload sentinels.
Zero is reserved solely as an empty private String cell, never a live String
handle (not even an empty String).

The explicit source-only `build --target web --profile internal-strings-v1`
package entry is specified separately in [Standalone internal String Web
package v1](WASM-INTERNAL-STRINGS-WEB-V1.md). It reuses these exact compiler and
runtime outputs; it does not silently select this profile for legacy builds.

Affected long-term matrix requirements are cross-backend semantic equivalence,
unique ownership/move safety, Wasm core/components and JavaScript/TypeScript.
All remain Partial, including the separate ordinary-Wasm settlement gap.

## Compiler entry and admission

`wasm::internal_strings::emit_module(&Program, &[String], InternalStringOptions)`
returns an immutable `InternalStringModule` or an existing stable compiler
diagnostic. Accessors provide module bytes, canonical descriptor JSON and the
bound JavaScript runtime source. This is compilation only, not a proof or
replay-authority API. HIR validation precedes profile admission and lowering;
malformed HIR remains `SPX-H006`, unsupported lowering remains `SPX-W111`.

Selection names 1..=32 distinct explicit stable function identities. The
descriptor and raw-wrapper ordinals use canonical stable-ID order independent
of request order. Public functions have at most eight value parameters, each
`i64` or `bool`, and an `i64` or `bool` result. The selected transitive closure
contains at most 256 monomorphic, acyclic functions. Internal signatures also
admit value `char` and owned-by-value String. The latter has canonical HIR
ownership `Own`, not `Value`; profile admission rejects forged ownership modes
without widening the public scalar boundary. Ordinary verified literals,
cloning reads, all seven String intrinsics, String equality/inequality,
branches, lazy Boolean flow, scalar matching/guards, mutable scalar bindings,
loops, internal calls, requires and ensures are covered. Text that a contract
copies for one read is released as soon as that contract holds, before the next
contract or the body runs (`language::text_contracts`). Later [Owned String Loops v1](OWNED-STRING-LOOPS-V1.md) admits owned
body storage and same-owner append. [Named String Length Conditions v1](STRING-LENGTH-CONDITIONS-V1.md)
adds exact `string_len(namedString)` inspection in conditions without a clone.
[String Condition Lifetimes v1](STRING-CONDITION-LIFETIMES-V1.md) admits
condition-local String temporaries at source level; this frozen Wasm selector
rejects them with `SPX-W111` ("String condition temporaries require
text-toolkit-v1"). Consuming an enclosing String in a condition remains a
source-level `SPX-T252` refusal. Repeated String settlement is exercised by
scalar-signature helpers that allocate and release Strings internally on each
iteration.
The v1 selector also retains its refusal of borrowed byte views rooted in an
owned String; the separate additive Text Toolkit profile owns that lowering
and its authenticated `SliceView` loan.
[Whole String Replacement v1](STRING-REPLACEMENT-V1.md) admits whole mutable
String replacement at source level. This frozen selector rejects replacement
with `SPX-W111` ("whole String replacement requires the explicit
string-replacement-v1 profile"). Bytes and other excluded owned assignment
targets retain `SPX-U105`; these additive String profiles do not widen them.

The explicit additive `emit_copy_variant_module` API is specified by
[Copy Variant String Settlement v1](WASM-INTERNAL-STRING-COPY-VARIANTS-V1.md).
It does not widen this entry's admission or select itself for the v1 Web route.

Resources, Bytes, nominal aggregates/variants, generics, foreign imports,
effects and unsafe blocks are outside this profile, not silently approximated.
Selected cycles and excessive derived stack/owner requirements are rejected
before module emission. This is not general ordinary-language admission.
These exclusions apply to the selected closure: unrelated valid declarations
do not alter its Wasm, descriptor or runtime bytes. The complete original HIR
is still validated first; invalid unselected source is not ignored. Only the
proved nominal-free selected profile skips whole-program layout discovery and
unrelated command/range scratch planning.

## Exact artifact and memory contract

Descriptor identity is `semaprax.wasm-internal-strings.v1`; runtime identity is
`semaprax.wasm-internal-strings.runtime.v1`. The descriptor binds selected
export signatures, the exact module SHA-256/length, fixed memory geometry,
derived stack/owner requirements and effective quota policy. Canonical JSON
uses the repository's deterministic rendering conventions. A digest binds
bytes, not source provenance, trusted execution or successful settlement.

The module uses one private unshared memory with initial and maximum four
64-KiB pages, no start function, table or imported memory. Frames occupy
`[0,65536)`; the mutable shadow-stack global starts at 65536. A fixed scalar
result word starts at 65536. UTF-8 literal data occupies `[196608,262144)`.
Selected bodies and contracts share one 65536-byte literal pool, deduplicated
by exact UTF-8 contents across functions. Admission checks this pool before
lowering and reports `SPX-W111` on overflow; unrelated valid literals do not
consume it. The older aggregate/v10 emitter retains its `SPX-W110` diagnostic.
The compiler derives complete selected call-path frame usage and rejects
anything above 65536 bytes. Engine stack exhaustion remains an unexpected
trap, not a recoverable language failure.

Generated bytes pass the existing Wasm structural validator before the
compiler returns any artifact. This is not execution or host-conformance
evidence. Before emission, selected bodies and contract expressions are limited to
65536 expression nodes and expression nesting depth 256. With the canonical
String lifecycle defined in [owned String variants v1](OWNED-STRING-VARIANTS-V1.md),
static String-drop work counts every `finalize_in_order` action across the
selected functions' CleanupPlan exits. The capacity epilogue also counts one
guarded finalizer for each runtime ownership leaf in its function. The combined
emission work is capped at 262144. Repeated occurrences on distinct exit paths
each count. The standalone caller owns the `SPX-W111`
refusal; the shared counter reports bounded-count failure, not an older
profile's diagnostic. Arithmetic in these inventories is checked. These limits
bound selected lowering work, not source parsing/HIR validation or total heap usage. The
16-MiB final module limit is checked after emission and is an output-size cap,
not a preallocation or peak-memory guarantee.

Raw wrappers `__spx_call_<ordinal>` accept only the scalar arguments and
return an `i32` status; they never accept a caller-chosen result pointer.
Raw memory and the mutable stack-pointer global are confined to the generated
trusted runtime and independent raw-ABI tests, never its safe facade. The raw
ABI itself is not a read-only or safe public boundary.
Every invocation starts with a zeroed result word; failure leaves it zero,
and successful result publication is after all non-result cleanup. The
trusted runtime verifies stack restoration and emptiness before exposing any
result and clears the scalar result scratch before returning.

## Closed private import ABI

All imports use `semaprax.internal-strings.v1`, in this exact order:

| Name | Wasm signature | Ownership |
| --- | --- | --- |
| `literal` | `(i32 pointer, i32 length) -> i64` | Mints from the immutable literal segment |
| `clone` | `(i64 handle) -> i64` | Borrows input; mints independent owner |
| `concat` | `(i64 left, i64 right) -> i64` | Borrows both; mints independent owner |
| `from_char` | `(i32 scalar) -> i64` | Mints valid UTF-8 for one Unicode scalar |
| `byte_len` | `(i64 handle) -> i64` | Borrows |
| `char_len` | `(i64 handle) -> i64` | Borrows |
| `eq` | `(i64 left, i64 right) -> i32` | Borrows; canonical Boolean |
| `starts_with` | `(i64 value, i64 prefix) -> i32` | Borrows; canonical Boolean |
| `contains` | `(i64 value, i64 needle) -> i32` | Borrows; canonical Boolean |
| `drop` | `(i64 handle) -> ()` | Authenticates and removes exactly one owner |

All mint operations are NONCONSUMING at this private boundary. Staged operands
remain in compiler-owned cells until mint success and explicit generated
drops, or the common failure sweep. This preserves source concat's consuming
semantics without a second, host-side ownership-commit rule. Mint returns zero
only for an explicitly checked quota refusal and records its first closed
capacity cause. The compiler checks zero immediately and selects private
adapter status 11, branching to the common String cleanup path. It must not
invent a CleanupPlan status source for a source-infallible allocation.

Status 0 is success; arithmetic statuses 1..8 and requires/ensures statuses
9/10 retain their existing compiler-domain meanings. Capacity 11 is a profile
policy outcome, not an additional language arithmetic or contract failure.
All other statuses, invalid handles, invalid Unicode/carriers, unexpected
host errors, throwing drops or Wasm traps cause absorbing poison. Generic
JavaScript exceptions are never converted into a recoverable capacity result.

## Runtime bounds and publication

Generation-time `InternalStringOptions` supplies optional byte limits. `None`
selects these defaults, `Some(limit)` is in force exactly as given up to the
hard maximum, and JavaScript cannot override either:

| Limit | Default | Maximum |
| --- | ---: | ---: |
| Per-value UTF-8 bytes | 65536 | 65536 |
| Live UTF-8 bytes | 1048576 | 16777216 |
| Cumulative allocated UTF-8 bytes per invocation | 16777216 | 67108864 |

Modules of the text toolkit that write to stdout or stderr have
[larger defaults](WASM-TEXT-TOOLKIT-V1.md#program-output). Byte limits may be zero (only zero-byte allocations fit). The conservative
owner bound is derived from actual selected function owner cells along the
maximum call path plus one transient mint, and must not exceed 65536. Optional
`max_live_owners` may lower the effective capacity to any value in
`1..=derived_capacity`; values above the derived bound are rejected, not
silently clamped. Empty Strings consume slots. Handles are monotonic nonzero
instance-local tokens, never reused; token-space exhaustion is another closed
capacity cause and is checked before allocation.

Before allocating a UTF-8 array, the runtime checks owner count, per-value
size, projected live bytes, cumulative bytes and token capacity in that order.
Projected live bytes include concat inputs AND the new output simultaneously.
Counters increase only for completed allocations; authenticated drop reduces
only live slots/bytes. Cumulative bytes never refund within an invocation.
No decode/encode round trip is needed for comparison, concatenation or search;
counting validates/scans scalar UTF-8 and substring search uses bounded space.
These are owned-buffer/slot bounds, not bounds on total JavaScript heap,
garbage collection, wall time or engine memory.

The generated ES module exports async `instantiate(bytes)`, authenticates a
bounded independent snapshot against its embedded exact module digest before
instantiation, and admits only an ordinary nonshared, nonresizable Uint8Array
carrier. It exposes a frozen `{ call(exportStableId, ...args) }` object, not
the imports, instance, memory, arena or raw handles. Inputs must be primitive
BigInt `i64` or Boolean values without coercion. The synchronous call returns
one frozen tagged outcome: scalar success; normalized language failure; or
capacity with a closed cause. Wrong argument shape is a pre-execution error;
unexpected runtime failures are terminal errors.

Busy/poison checks precede invocation work. Reentry sets absorbing poison even
if a nested exception is caught. Before outward success, language failure or
capacity publication, the arena must ALREADY be empty, live bytes zero, stack
restored, result/scratch facts consistent, and status/capacity cause coherent.
No `finally { entries.clear() }` may conceal missing generated drops. The next
invocation resets cumulative accounting only after the previous invocation has
proven settlement. Unexpected exceptions/traps do not claim cleanup or permit
reuse. Removing owned references is not a promise of synchronous garbage
collection or release of physical operating-system pages.

## Required evidence and nonclaims

Author success and stable diagnostic regressions with canonical source/Graph
witnesses. Compare scalar values and normalized language failures with native
C11 O0/O2 and the opt-in internal-String interpreter. Separate raw-module
accounting fixtures must observe exact mint/drop identities, zero survivors,
untouched failure output, repeated loop/call reuse, scalar assignment and the
unchanged String-assignment diagnostic,
late-argument failures, requires/ensures, guarded-match fallthrough, lazy
branches and embedded-NUL/multibyte String operations.

Hostile evidence covers exact/+1 owner/live/cumulative limits, empty owners,
concat overlap, each mint's capacity refusal, recovery after checked capacity,
wrong/stale/double drops, unexpected host errors, traps, reentry, forged module
bytes and input carriers. Compatibility witnesses cover unchanged ordinary and
earlier Project artifact paths. Selected local execution is recorded below;
format/diff inspection cannot satisfy these executable gates.

No fuel, deadline, cancellation, general sandbox, recursive-call guarantee,
trap recovery, Component Model runtime, public owned String boundary, package
promotion or overall production-readiness claim follows from this profile.

### Authored gate inventory

`tests/wasm/internal_strings_v1.rs` contains the canonical/Graph, normalized
interpreter/native O0/O2, raw Wasm all-reached-mint refusal, safe-facade,
generation-time quota and stable admission regressions. Its private
`raw.mjs` oracle is independent of the production arena. The `host.mjs`
engine-fault wrappers are test-only simulation: they exercise absorbing
poison after initialized ownership and caught reentry, not recovery from a
real engine crash. Boolean-return mint sites are also fault-injected.

Compiler units in `src/wasm/internal_strings/tests.rs` cover the fixed module
shape, unsupported profile boundaries, guarded matching and selection facts.
The `src/wasm/internal_strings/tests/nesting.rs` child exercises 32 nested blocks, unary/binary operations,
calls, conditionals, scalar matches and mixed composition on the ordinary test
thread stack. The separate healthy String work fixture must actually emit a
module after admission, not stop at an earlier budget refusal. These are
compiler regressions, not a general host-stack or depth-256 execution guarantee.
Literal-pool exact/+1 UTF-8 and legacy-diagnostic checks live in
`tests/wasm_internal_strings_v1/literal_bounds.rs`; private exact/+1 cleanup-work
counts and a real selected over-limit source have separate unit witnesses.
Private host units in `runtime/tests.rs` and `runtime/tests/arena.mjs` cover
byte/slot accounting, UTF-8/carrier rejection and terminal token exhaustion.
The token boundary uses a uniquely asserted test-only initial-counter splice,
not a public runtime counter override.
They also require genuine resizable-buffer rejection, ordered quota ties without
payload allocation, and absorbing poison after a second mint following refusal.
The facade fixture mutates the caller's module buffer before the first async
boundary completes and verifies that the authenticated snapshot is independent.

Earlier ordinary/native-v10/interpreter loop fixtures are corrected to obey
source admission; v10 retains one String across a Copy-only loop instead of
claiming per-iteration allocation. Existing legacy artifact known-answer
tests remain required. Calling an old emitter before/after the new
one is only state-isolation evidence, not a substitute for revision-to-revision
byte preservation.

### Local validation record

The 2026-08-31 isolated batch is based on `f24bbc4`, not the concurrent hosted
repair head. Linux AArch64 Rust 1.88/Clang 14/Node 24.3 runs use the existing
offline, network-disabled container with default test-thread stacks. On the
batch after the parser/aggregate-dispatch splits, all 80 selected cleanup-plan,
internal-String interpreter, Wasm profile, private host and Web-entry unit tests
pass. These include exact/+1 work accounting, the real selected work refusal,
all seven 32-level nesting shapes and the healthy nested String emitter.
The same eight nesting/healthy-emission tests pass on macOS AArch64 Rust 1.98.
Strict Clippy passes for the compiler library and the four String/legacy
interpreter/native integration targets.

After both structural stack fixes, all 84 selected Linux integration tests
pass: eight opt-in interpreter, twelve ordinary interpreter, six ordinary
native String, nine standalone Wasm, and 49 contextual-match/record syntax,
generic record/variant, refutable-match and executable aggregate/record-pattern/
variant preservation cases. Clang O0/O2 and Node are actually provisioned;
ordinary interpreter parity is mandatory, not skipped when tools are missing.
The two frozen ordinary interpreter envelope goldens remain unchanged.
The ordinary native suite's two provisioned ASan/UBSan fixtures were then
explicitly selected and both passed at O0/O2. Their default ignored status is
not counted as a pass. This sanitizer evidence belongs to native generated C,
not Wasm or interpreter heap behavior.

Independent pre-refactor packages were retained before rebuilding the compiler.
All eight standalone String package files and all five ordinary record package
files are byte-identical after rebuilding and generating fresh packages. This
is not a comparison of two emissions from the same compiler binary:

| Artifact | SHA-256 |
| --- | --- |
| Pre-refactor compiler | `a7859f28ccdd605e3a1561875e727b7d0ebbdd5b4a0b0651525a839e7d185ba7` |
| Post-refactor compiler | `e0fad44967825d076935433fa4d7c72fd157f375f4c0edc9068f8ef1b33eaddc` |
| Standalone String `app.wasm`, both | `a538597674a78ddd864fff0319ad27b14bc0cede2acd98323ae82a09c839232c` |
| Ordinary record `app.wasm`, both | `0b3dbc360f2f6a747de86d1cafbc3fb4e56f82c2c33531ce9604babb9ecf288e` |

The String source is `tests/interpreter_internal_strings_v1/source.spx`, selected
by the ten `case.content/requires/ensures/late/first/nested/branch/loop/recover/scalar`
identities; the ordinary source is `examples/records.spx`. These two preservation
witnesses do not establish every legacy Project package or backend artifact.

This is selected local evidence, not a full-quality, current hosted-head,
Windows/MSRV, browser, Component Model, package-release or production claim.
No stack-size override, cleanup-cap increase, relaxed warning or ignored
regression is part of these corrections. Materialization-work counters bound
charged operations, not CPU time, peak heap or copied identity bytes.
