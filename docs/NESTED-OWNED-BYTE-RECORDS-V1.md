# Acyclic nested owned-byte records v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: language, HIR, cleanup, interpreter, native, Wasm, and evidence
maintainers.

## Purpose and boundary

This contract extends flat Owned Byte Record v1 to a bounded tree of
monomorphic records. It covers internal moves, cleanup, and synchronous shared
loans without widening the public aggregate ABI.

An admitted root record is acyclic by value, contains at least one transitive
owned `Bytes` leaf, and contains only:

- direct `Bytes` fields;
- direct admitted Copy scalar fields; or
- another admitted monomorphic record.

The maximum record depth is **64**, the maximum transitive owned-leaf count is
**256**, and the maximum fields examined while classifying one root is
**4,096**. Every addition and work charge is checked. Exact-bound inputs are
accepted; the first additional depth, owned leaf, or field is rejected before
HIR or target admission. Classification must use an explicit bounded worklist,
not an unbounded host-language recursion stack.

Generic records, variants, `String`, arrays, slices as stored fields, authored
resources, classes, recursive types, mutation/update, ownership-aware recursive
patterns, imports, FFI, Project exports, Components, and public aggregate ABIs
remain closed. The existing recursive-type diagnostic remains authoritative.
Shapes outside this closed profile retain `SPX-T268` rather than being
partially lowered.
A storage-declaration refusal finishes the other declaration checks and returns
their diagnostics before checking executable signatures or patterns. Native
import failures retain their existing diagnostic priority; invalid storage does
not acquire a partial executable profile through later checks.

[Owned String Records v1](OWNED-STRING-RECORDS-V1.md) defines the additive
internal profile for bounded records mixing owned String and Bytes leaves.
Its source/HIR admission does not reinterpret this byte-only profile or widen
public aggregate ABIs. Unsupported arrays and stored views remain refusals;
the older declaration-before-pattern regressions retain that boundary while
keeping their original mixed-String programs as explicit acceptance controls.

The separately versioned [Acyclic Nested Owned-Record Exact Destructuring
v1](NESTED-OWNED-RECORD-DESTRUCTURING-V1.md) owns the bounded successor profile
for recursive `match own` and `match borrow`. It does not reinterpret this
contract's v7/v26/v27 bytes or widen its public boundaries.

The separately versioned [Acyclic Nested Owned-Record Immutable Update
v1](NESTED-OWNED-RECORD-UPDATE-V1.md) owns the bounded successor profile for
top-level `base with { ... }` reconstruction. It does not reinterpret this
contract's v7/v26/v27 bytes or admit dotted mutation, resources, variants,
generics, Project exports, Components, or public aggregate ABIs.

## Stable places and type facts

Every transitive leaf is addressed by one root `ValueId` and the complete
declaration-ordered vector of stable field declaration IDs. Display names,
source offsets, target offsets, and generated symbol fragments never identify
ownership. Source verification and resolved-HIR validation independently
derive the same bounded shape and exact paths.

The root and every nested owning record are non-Copy and sized. Copy siblings
carry no cleanup slot. Every `Bytes` leaf receives one independent liveness
flag and lifecycle under its complete path. A record with all of its `Bytes`
leaves initialized is not necessarily a completed value: a later Copy
initializer may still fail.

## Construction, movement, and cleanup

Constructor expressions evaluate fields left to right in authored declaration
order. A failure cleans only the successfully completed owned-leaf prefix, in
the exact reverse of actual completion. It never infers whole-value completion
from leaf count.

A completed whole-record move:

1. authenticates the complete source shape and epoch;
2. transfers every live descendant in recursive declaration order;
3. clears every descendant source flag as one canonical transition; and
4. creates one destination epoch with the same exact field-ID paths.

No interpreter or backend may implement this with an owning clone, shallow
aggregate assignment, `memcpy`, or Wasm `memory.copy`. Finalization consumes
the exact reverse recursive declaration order. Prefix and descendant moves may
not duplicate, omit, sort, or repair flags.

Owned call arguments stage left to right. Pre-commit failure leaves every
caller owner live. One existing `CallCommit` transfers all staged owners
together; callee failure never reacquires them. An owned provisional result is
published only after postconditions and non-result cleanup. The first selected
failure remains sticky over every recursive cleanup action.

## Nested synchronous shared loans

`bytes_as_slice` may borrow a transitive `Bytes` leaf from an exact named owned
root through a nonempty stable field-ID path. The path must resolve entirely
through records admitted by this contract and terminate at exactly `Bytes`.
Constructor temporaries, borrowed roots, variant cases, substitutions, and
non-`Bytes` leaves remain rejected.

The Shared Loan Plan retains the complete owner place. A live loan blocks a
move, assignment, owned match, or transfer of the leaf, any owning ancestor, or
any descendant. A disjoint sibling remains independent. Direct aliases and
range reborrows preserve the same complete place and cannot outlive their
parent. Loans remain synchronous, immutable, non-escaping, and target-neutral;
they create no runtime owner or cleanup action.

## Versioned proof surfaces

Nested owned-record functions select `semaprax.cleanup-plan.v7`. The v7 plan
retains the existing inventory and transition vocabulary but admits complete
multi-field record paths and authenticates the bounded recursive shape,
construction history, whole transfer, call commit, cleanup order, and result
publication. The canonical builder and independent replay must derive the
shape separately from already validated HIR and compare every byte-significant
field exactly.

Programs requiring nested ownership select additive `semaprax.graph.v26`.
Programs also carrying a nested projected Shared Loan Plan select additive
`semaprax.graph.v27`. V27 is not interpreted as v26 or v24. Programs outside
this tranche retain their previous cleanup and Graph schema and exact bytes.
Any combination not explicitly representable by the selected schema fails
closed rather than masking an older ownership, variant, native-import, or loan
contract.

Serialized plans and graphs are proof data. They grant no execution, source,
filesystem, process, publication, or ABI authority.

## Graph v87 and a separate byte reader

Graph v87 covers a single-file program that moves a nested byte payload into
a helper and reads it there (#4011). The [example](../scripts/verification_audit/ownership/flat_helper.spx)
uses `byte_get(bytes_as_slice(value), 0usize)`. The helper owns `value`.
Its read does not borrow from the caller after the transfer. No view escapes.

The selector in [direct_byte_read.rs](../src/graph/nested_owned/direct_byte_read.rs)
requires nested owned storage and at least one separate reader. Every
loan-bearing function must have one owned `Bytes` parameter, optional
scalar parameters, a scalar result and no nested storage or contracts.
The borrowed call at argument zero and the slice view must have the same
unprojected root and no parent. The view must be the actual operand of
the byte read. A named view, unrelated loan or additional projected loan
falls outside this profile.

Only the complete ordered functions of the retained program may select
this profile. Full HIR, loan, byte-capacity and cleanup checks apply. The
graph contains the existing loan and cleanup plans, including guards and
exit order. Detached parts, foreign function lists, generic instances,
imports and effectful functions cannot use this selector. Frozen evidence
and legacy projection routes refuse v87. Ordinary projected nested reads
retain v27. The new selector grants no workspace or host ABI authority.

### Graph v88 and local array ranges

Graph v88 admits the [sized workload](../scripts/verification_audit/ownership/sized.spx)
under the same nested storage and direct reader restrictions as v87.
A loan-free constructor returning a nested byte record may initialize a
field directly with `bytes_copy(byte_range(view, start, end))`. The named
view must come directly from `array_as_slice` on an immutable local array
literal or repeat. Literal bounds must satisfy `start <= end <= length`.
This profile also allows `i64_from_u8` for the checked arithmetic example.

The graph records the root, extent and producer of the view, the range
bounds and the cleanup status source. A named intermediate range, a
computed end or bounds outside the array cannot select v88. Frozen
evidence and legacy projections refuse v88. Execution rules are unchanged.

### Graph v89 and mixed task scopes

A program that combines the direct reader with a [mixed task scope](TASK-SCOPES-V1.md)
can select Graph v89. In each nested function with loans, the loans must
form one chain from the same nested byte field, through its named views
and optional ranges, to the first argument of a reader task. That scope
must also contain a consuming task. Every range in the function must
belong to the chain. Separate array-range construction remains outside
this profile. Reader helpers can borrow a byte slice and convert its
length with `i64_from_usize`.

The complete current program must pass HIR, loan, byte-capacity and
cleanup replay. The HIR validator checks the borrowed path against
every moved path at scope entry. Serial execution respects the same
source order as other mixed scopes. Frozen evidence and legacy graph
routes refuse this composition.

### Graph v90 and sibling views

An [inline view helper](INLINE-BYTE-VIEWS-V1.md#select-a-field-of-an-owned-record)
can select one of two named slices of a record. The other field may move
after its own last use. Testing the record root alone would conflate the
two loans.

Graph v90 extends the mixed task profile when a nested function has two
chains on distinct nested byte fields of one root. It tracks the most
recent loan separately for each ordered path. Each slice must name the
previous loan on its own path as parent, starting without a parent.
The reader's first argument must borrow the final loan on the selected
path. Other nested functions with loans may still have one chain. All
ranges must belong to those chains. A reader can widen a byte with
`i64_from_u8`. The usual HIR and plan checks still verify the complete
program before emission. This adds no dispatch or lifetime authority.

[Two field selections](../tests/language/printing_web/inline_views/records.rs)
exercise the authored graph, graph replay, the lowered report and execution.
A changed field path fails replay. Legacy and frozen evidence routes
refuse this graph.

### Graph v91 and task record transfers

When a mixed scope in the direct-reader profile passes a whole byte
record or a complete record subtree to a consuming task, it selects
`semaprax.graph.v91`. The reader still needs the checked projected
loan chain from v89 or the sibling chains from v90. Those profiles
retain their existing limits on helper bodies and ranges. An ordinary
record move alone does not select this composition.

The [task facts](TASK-SCOPES-V1.md#moving-records-into-tasks) name the
root and each field down to the record being transferred. The commit
names the consuming call. The callee's plan determines how its live
leaves are settled. The program must pass HIR and plan replay before
projection. The [graph cases](../tests/language/printing_web/task_captures.rs)
exercise both task orders, a redirected path, a forged overlap at last
use, the bounded context and refusal by legacy evidence routes.

### Graph v92 and scalar arguments

In a mixed projected scope from v89 through v91, a reader or consuming
task that also takes scalar arguments selects `semaprax.graph.v92`.
The reader's loan names the actual argument position of the borrowed
slice. The consuming call records the parameter where ownership transfers.
A preceding task can supply a scalar without changing either capture.
A consuming task that [takes several owners](TASK-SCOPES-V1.md#moving-several-owners-into-one-task)
also selects v92, with one commit parameter per owner. The profile keeps the same origin, parent-chain and disjointness checks.
Legacy projections and frozen evidence routes refuse this composition.
[The focused cases](../tests/language/printing_web/task_captures.rs) also
check a forged schema and a transfer directed at the wrong argument.

## Runtime lowering

The reference interpreter, native C11 backend, and Core Wasm backend consume
only independently validated HIR and CleanupPlan v7. Each uses the complete
stable-ID path for owned storage, movement, and borrowed projection. Target
layout remains an implementation detail and cannot replace semantic paths.

Native C11 must produce identical outcomes and cleanup traces at `-O0` and
`-O2`. Core Wasm must validate structurally and execute under the existing
bounded owner-token model. An invalid path, missing carrier, flag disagreement,
or impossible shallow move is an invariant failure before payload access,
cleanup, or result publication; it is never normalized to an ordinary source
failure.

For ordinary byte record parameters with scalar results, the interpreter
can execute a terminal plan after the body exits if every action refers to
a parameter byte leaf. If the plan also names an ordinary local
`Bytes` binding, the interpreter can execute the complete vector in the
root block on operation failure or on success without postconditions.
The local must still be live when the plan runs.
It checks the entire vector first. A moved prefix
has no remaining payload. A failed operation selects its own frame's exit,
so an error in a callee selects the caller's call site on propagation.
The [observed releases](../scripts/verification_audit/OWNERSHIP-WORKLOAD.md#interpreter-release-order)
cover this subset. They do not establish parity for arbitrary exit plans.

## Evidence gate

Promotion requires all of the following at one exact revision:

- canonical source round trips, stable field identities, and exact type facts;
- exact and plus-one depth, owned-leaf, and field-work boundaries;
- cycle and every excluded-shape rejection with stable diagnostics;
- hostile HIR mutation of root, type, field path, ownership, loan parent, and
  last-use edges;
- hostile CleanupPlan mutation of every leaf, epoch, construction prefix,
  transition, call commit, finalizer order, status source, and publication;
- failure injection after every initializer, including a trailing Copy field
  after all owned leaves, and before/after every call commit;
- branch, loop, whole binding, own parameter/result, callee failure,
  provisional result, nested view/reborrow, ancestor conflict, sibling
  independence, last-use release, and repeated-entry cases;
- identical normalized interpreter, native `-O0`/`-O2`, and Node/Core-Wasm
  behavior and cleanup traces;
- native ASan/UBSan evidence and tight Wasm owner-capacity exact/plus-one
  evidence; and
- byte-frozen legacy CleanupPlan v2-v6, Graph v1-v25, Project v1-v10, public
  package, ABI, and generated-consumer fixtures.

Source-layout assertions, compilation, a single backend, or a serialized plan
alone do not satisfy this gate. Until the complete executable corpus passes,
the affected completion-matrix rows remain Partial.

## Nonclaims

This contract does not provide recursive variants, generic owned aggregates,
mutable or escaping borrows, closure or task capture, public borrowed calls,
aggregate mutation, stable layout, a Project v11 profile, C/Rust/WIT/Component
ABI, allocator transfer, foreign ownership, concurrency, or production support
by itself. It is one bounded internal semantic and three-engine execution
tranche toward general ownership and lifetime safety.

## Private admission-query storage

The HIR classifier retains only an owned-byte leaf count and examined-field
count. Cleanup and loan consumers still independently derive complete stable
field paths. Its bounded active record stack compares full structural types,
without formatting identity keys; flat admission substitutes every field in
order without collecting a result vector. Saved pre-change classifiers own the
unlimited-budget verdict and facts oracle. Allocation controls cover query
construction through Drop; they establish neither a funded whole validator nor
a production workspace memory-fit result. Existing sticky caller refusal and
all language bounds remain unchanged.
