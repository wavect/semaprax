# Owned Byte Record Algebra v1

Audience: language users, tool authors, and compiler contributors.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Public aggregate ABI and
broader ownership support remain separate.

## Purpose

This is the first non-Copy record execution path whose ownership follows the
record's structure. It admits only flat monomorphic records with at least one
direct `Bytes` field and any number of direct Copy-scalar fields. It adds no
public aggregate ABI and does not widen variants, generics, components, Project
exports, callable interfaces, or native Rust interoperability.

The additive [Acyclic Nested Owned-Byte Records
v1](NESTED-OWNED-BYTE-RECORDS-V1.md) owns the separate bounded successor
profile for monomorphic record trees. It does not reinterpret this flat v1
contract or its frozen schemas.

## Closed admission

An admitted record:

- is monomorphic;
- contains at least one direct `Bytes` field;
- contains only direct `Bytes` or already admitted Copy-scalar fields;
- has no nested owned-byte record, variant, resource, array, slice, string, or
  generic field; and
- remains outside every public parameter and result boundary in this tranche.

The exact irrefutable record pattern must list every declared field once. A
plain `match` remains the existing Copy-only operation. A non-Copy record must
select exactly one explicit mode:

```semaprax
match own packet {
    Packet { payload, marker } => marker,
}

match borrow packet {
    Packet { payload, marker } => marker,
}
```

`match own` consumes one owned record value and transfers every direct owned
field into its exact arm binding. Every droppable field must be bound; wildcard
discard is rejected. `match borrow` accepts one named owned or borrowed record
place, creates arm-scoped borrowed bindings, transfers no cleanup epoch, and
leaves the owner available after the arm. Explicit modes on Copy records and
top-level wildcard explicit matches are rejected with `SPX-O117`. A plain
match on a non-Copy record remains `SPX-O111`.

### Return an independent owner from a borrowed match

An ordinary monomorphic function can borrow a flat byte record in a
single exhaustive arm and return a flat byte record that it owns
independently. For example, a decoder can advance an owned cursor while
reading a range from another record.

```semaprax
fn advance(cursor: own Cursor, window: borrow Window) -> Cursor {
    match borrow window {
        Window { data, position } => {
            let view = bytes_as_slice(data);
            step(cursor, byte_range(view, 0usize, position))
        },
    }
}
```

The graph records the scrutinee mode as `borrow` and the result mode as
`own`. The caller retains the window. Moving its borrowed data into the
cursor is rejected with `SPX-O108`. Moving the independent cursor twice
is rejected with `SPX-O101`. Normal staged call cleanup applies if the
range fails after the cursor argument was staged. The
[focused cases](../tests/language/owned_record_outcomes.rs) cover this
addition separately from the original hosted baseline.

## Ownership representation

Type facts distinguish `needs_drop` from user-resource containment. `Bytes`
makes its enclosing record non-Copy and drop-aware without pretending that the
record contains an authored resource lifecycle.

Cleanup inventory and CleanupPlan v5 address direct byte fields as projected
places:

```text
StorageId(record epoch) / FieldId
```

Each projected leaf has one compiler-owned Bytes lifecycle and one liveness
flag. `match own` contains an exact projected `Transfer` for every such leaf
into the corresponding arm binding. The source flags become dead at that
transition. The arm child region settles the binding leaves in canonical
field order. `match borrow` creates the arm region but no transfer and leaves
the source flags unchanged.

Transfer order follows the authenticated declaration inventory even when the
exact source pattern lists fields in a different order. During construction,
cleanup reverses actual initializer completion order until the whole record
completes: filling every owned field does not imply that later Copy initializers
have succeeded. Independent replay checks these boundaries without sorting or
repairing the emitted transition or finalizer vectors.

Independent replay derives schema selection, record inventory, binding
ownership, projected transfers, arm-region settlement, and finalizer order
from authenticated HIR rather than trusting the emitted plan. Replay rejects
schema substitution, forged modes or bindings, wildcard-owned fields,
projection drift, moved storage, missing transitions, and missing finalizers.
Legacy programs retain their prior CleanupPlan schemas and exact output.

## Replacing a moved buffer

This extension has focused local evidence only. The v0.4.0 baseline
above covers the original profile.

A flat record can be rebuilt after a field move. For a record with two
`Bytes` fields and a scalar tag, both of these updates preserve the tag.

```semaprax
let old = pair.left;
let repaired = pair with { left: replacement };
let a = repaired.left;
let b = repaired.right;
let reversed = repaired with { right: a, left: b };
```

The base must be an unprojected owned binding of a monomorphic record in
the flat profile above or a [flat concrete generic instance](CONCRETE-GENERIC-OWNED-BYTE-RECORDS-V1.md#replacing-a-moved-field)
in an ordinary function. Every missing field must be a direct `Bytes` field
moved on every incoming path and named exactly once in the update. A read
of the incomplete record or an uncovered move gives `SPX-O109`. An
uncertain move gives `SPX-O110`. A live loan of even a retained sibling
blocks the update (`SPX-T265`). A moved root, a projected base and an
application-defined resource remain outside this rule. For a nested record,
see [replacing a partially moved subtree](NESTED-OWNED-RECORD-UPDATE-V1.md#replacing-a-partially-moved-subtree).

When an initializer reads the base, the existing
[parser rule](../src/parser/inferred/updates.rs) stages the reads first.
For example, `pair with { right: pair.left, left: pair.right }` moves both
fields to temporaries and fills both holes. Moving just `pair.right` into
`left` leaves `right` uncovered and fails the check.

The lowered update consumes the remaining base before evaluating its
initializers. The plan stages live buffers in declaration order, including live
buffers about to be displaced. An empty set still opens an update region.
Each successful replacement becomes owned by the result in source order.
If a later expression fails, cleanup settles completed replacements and
the staged owners. The original moved buffers remain the responsibility
of their new owners. A missing buffer contributes no transfer or drop.

[Replay](../src/cleanup_plan/replay/record_repair.rs) derives missing
fields from the function's checked ownership flow. The [graph
test](../tests/language/owned_record_updates/repair_plan.rs) substitutes
a moved field for a live transfer and adds an extra finalizer in a second
trial. Both must fail validation. The [execution
tests](../tests/language/owned_record_updates.rs) cover retained and
displaced siblings, swapping two moved buffers and late failure.

### Repairing a conditional move

A flat monomorphic record can also give up a different buffer on each
branch and be repaired immediately. For example, take one side for
inspection and replace both sides.

```semaprax
let old = if pick { pair.left } else { pair.right };
let repaired = pair with { left: bytes_zeroed(4usize), right: bytes_zeroed(6usize) };
score(repaired) + (byte_len(bytes_as_slice(old)) as i64)
```

The [source rule](../src/parser/inferred/conditional_repair.rs) puts the
binding, update and result inside each arm of the same conditional.
The formatter prints these two branches. The condition runs once. Only
the selected arm executes, with its own transfer and cleanup plan. In the
example, the first arm stages only `pair.right` and the second stages only
`pair.left`. Either arm may instead allocate `bytes_zeroed(1usize)`
with a literal size. That arm stages both live buffers. Every field that
either arm might move needs exactly one replacement.

This spelling applies once at the end of an ordinary, pure, nongeneric
function returning a scalar without contracts. Use a whole owned parameter
or a local made by a direct record constructor or a known nongeneric factory.
Use immutable, unannotated bindings. The update can also be the only
argument to the final call. The copied update and result are straight-line
scalar, name, field, update and ordinary call expressions with at most
128 expression nodes in total and depth 16. The rewrite never duplicates
a loop, closure, declaration of a function or nested scope. Existing loan
and move checks apply in each branch. Other uncertain moves, including
those of nested or generic records, retain the ordinary refusal above.

## Executable backends

The reference interpreter stores fields by persistent declaration identity,
not source display name. Owned matching uniquely consumes the record carrier;
borrowed matching uses an arm-scoped alias that must settle before a later
owned use.

Native C11 and Core Wasm use the existing compiler-owned Bytes carrier and
CleanupPlan liveness epochs. A record containing Bytes must never be copied by
`memcpy`, `memory.copy`, or a shallow aggregate assignment. Construction and
owned destructuring move each authenticated carrier independently and poison
the source carrier. Borrowed destructuring aliases without changing liveness.
Cleanup remains guarded and exact-once on success and every admitted failure
path.

## Versioned projections

- Graph v21 serializes explicit `own`/`borrow` match modes. A legacy Value
  match omits the field and preserves its earlier schema bytes.
- CleanupPlan v5 is selected only when an explicit ownership match occurs.
  Existing v2, v3, and v4 programs retain their prior selection and bytes.
- Consumers that have not explicitly admitted Graph v21 remain fail-closed.

## Evidence boundary

The maintained corpus covers source round-trip and diagnostics, hostile HIR and
replay mutation tests, interpreter execution, native C11 execution at `-O0` and
`-O2`, and Node/Core-Wasm execution. Runtime cases cover multiple direct byte
fields, borrow followed by own, repeated entry, exact-once cleanup, and failure
settlement. The admitted implementation is **HOSTED GREEN** for v0.4.0.
Historical local executions retain their original provenance; neither they nor
release CI widen this profile into a public aggregate ABI.
