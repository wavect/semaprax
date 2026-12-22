# Owned Byte Variant Algebra v1

Audience: language users, tool authors, and compiler contributors.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Public aggregate ABI and
broader owned propagation remain separate.

The additive [Generic Owned Result v1](GENERIC-OWNED-RESULT-V1.md) tranche is
implemented separately. It extends exact residual propagation to
`Result<Bytes, E>` and explicit generic functions; the frozen profile below
continues to define its earlier admitted shapes and bytes.

## Purpose

This is the first non-Copy sum execution path. It admits flat monomorphic
authored variants with at least one direct `Bytes`
field, a bounded concrete authored-generic extension with one owned case, an
additive exact two-owned-case authored shape, and the compiler-owned `Option<Bytes>`,
`Result<Bytes, i64|bool>`, `Result<i64|bool, Bytes>`, and exact
`Result<Bytes, Bytes>` instances. The exact compiler-owned two-sided Result
also admits postfix `?` only when source, residual, and enclosing result are
all exactly `Result<Bytes, Bytes>`. It does not create a public aggregate ABI
or admit mixed/general/nested owned propagation, broader multi-case generic
instances, nesting, components, Project exports, callable interfaces, or
native Rust interoperability.

The additive [Generic Authored Variants v1](GENERIC-AUTHORED-VARIANTS-V1.md)
profile extends private function composition over the existing one-owned-case
concrete carriers, with independent validation of every Copy substitution.

## Closed admission

An admitted authored variant:

- is monomorphic, or supplies one exact direct `Bytes`/Copy-scalar argument for
  every parameter of an explicitly identified authored variant;
- contains at least one direct `Bytes` field;
- contains only direct `Bytes` or already admitted Copy-scalar fields; and
- contains no nested record or variant, resource, array, slice, string, or
  unresolved generic field. In the one-owned generic profile, a concrete
  instance has exactly one case with one or more substituted `Bytes` fields and
  no `Bytes` field in another case; monomorphic authored variants retain their
  existing multi-case behavior. The additive two-owned profile instead requires
  exactly two parameters, the exact argument vector `[Bytes, Bytes]`, exactly
  two cases, and owned fields in both cases. It remains an explicitly identified
  authored variant and does not reinterpret the compiler-owned `Result`.

The compiler-owned two-sided profile admits only the authenticated prelude
identity `Result<Bytes, Bytes>` with its exact `Ok.value` and `Err.error`
members. Source cannot redeclare or approximate that authority. Unsupported
prelude arguments remain closed. Owned postfix `?` admits only the exact
`Result<Bytes, Bytes> -> Result<Bytes, Bytes>` propagation shape; mixed
arguments, nested payloads, generic-function carriers, and non-Result
approximations remain closed.

Explicit owned and borrowed matching is exhaustive, guard-free, and lists
every case with its exact declared field inventory:

```semaprax
match own value {
    Choice::None {} => 0,
    Choice::Data { payload, marker } => marker,
}

match borrow value {
    Choice::None {} => 0,
    Choice::Data { payload, marker } => byte_len(bytes_as_slice(payload)),
}
```

Use `match own` to consume the active case. It transfers every direct owned
field to the corresponding arm binding; an owned wildcard cannot hide a payload.

Use `match borrow` with one unprojected named owned or borrowed place.
It creates aliases that last only for the arm, transfers no cleanup epoch, and
leaves the owner available afterward. In v1, explicit owned and borrowed arms
return Copy scalars.

## Conditional ownership representation

Only the authenticated active union case is live. Cleanup Inventory v2 stores
each leaf under a stable case-qualified path:

```text
StorageId(variant epoch) / CaseId / FieldId
```

CleanupPlan v6 represents a dynamic variant as a closed conditional case
group rather than marking every case live. `InitializeVariant` authenticates a
callee result tag and activates one case. `TransferVariant` maps one dynamic
case inventory to another without widening inactive authority.
`AuthenticateVariantCase` converts a conditional group to the selected case
before `match own` transfers its fields. Ordinary projected `Transfer` remains
the exact field move after selection. Payload-free and Copy-only cases remain
explicit members of the conditional case domain with an empty owned-leaf list;
their authenticated selection is carried by the tag and is never inferred
from the presence of a live cleanup flag.

Construction checks the complete selected payload before sealing its conditional
state. That state retains the full declared case domain, including when a local
or direct constructor feeds an exhaustive owned match. Each arm's tag edge
authenticates its case before materializing payload ownership; retaining the
closed domain does not initialize inactive runtime flags. Independent replay
rebuilds that domain from HIR and rejects missing or forged case authentication.
The closed tag domain is distinct from reachable cleanup obligations: a direct
constructor contributes only its selected case's owned leaves, and branch
joins retain the union of cases actually constructed. An authenticated match
edge independently derives that case's complete payload inventory from HIR.
Thus exhaustive match checking retains every declared case without adding an
unconstructed case to a postcondition-failure or yield cleanup vector.

Exact owned postfix `?` evaluates its operand once. The `Ok` edge authenticates
`core.result.ok` and moves only `Ok.value` into the owned expression result.
The `Err` edge transfers the complete dynamically selected Result into
provisional result storage. Normal and residual inventories join before shared
postconditions; replay merges only ownership inventories for states with the
same pending/selected failure, staged-result, and publication state. A failing
postcondition finalizes the complete guarded `Ok`/`Err` domain before returning
the already selected sticky failure. A successful postcondition publishes the
provisional Result without finalizing it.

Independent replay rebuilds the case domain, paths, conditional groups,
transitions, call commit, arm settlement, and finalizer order from HIR.
It rejects foreign tags or fields, forged modes or ownership, live inactive
cases, whole-union Copy operations, missing transitions, and cleanup drift.
Earlier CleanupPlan schemas keep their exact bytes.

## Executable backends

The interpreter keys carriers by concrete type and stable variant, case, and
field identities. Owned matching uniquely consumes the active payload;
borrowed matching creates an arm-scoped alias.

Native C11 and Core Wasm validate the tag before any union payload access.
Construction evaluates fields left-to-right, moves only selected owned fields,
and publishes the tag last. Dynamic parameters, calls, and results move the
selected case field-by-field. Inactive fields must remain dead. Borrowed calls
carry authenticated byte-leaf aliases without transferring ownership. A
variant containing `Bytes` is never moved with a shallow aggregate assignment,
`memcpy`, or `memory.copy`; every exact cleanup remains flag-guarded on success
and admitted failure paths. Invalid tags and any tag/liveness disagreement are
backend invariant failures: native terminates and Core Wasm traps out of band
before reading or finalizing a payload or publishing a result. They are never
translated into an ordinary language failure status.

## Versioned projections

- Cleanup Inventory v2 introduces stable case-qualified conditional leaves.
- CleanupPlan v6 introduces conditional initialization, dynamic transfer, and
  selected-case authentication while preserving all earlier schemas.
- Graph v22 serializes the exact conditional inventory and transitions while
  preserving legacy graph bytes for programs outside this tranche.
- In complete expression objects for explicit `match own` and `match borrow`,
  `ownership_mode` describes the match and `result_ownership_mode` describes
  the result. This corrects a duplicate JSON key in the shared Graph v21+
  projection. Regenerate affected byte receipts. Value matches retain their
  original result field and compact agent contracts retain the explicit mode.
- Consumers that have not explicitly admitted these versions remain
  fail-closed.

## Evidence boundary

The maintained corpus covers source round-trip and stable diagnostics, hostile
HIR and replay mutation tests, interpreter execution, native C11 execution at
`-O0` and `-O2`, and Node/Core-Wasm execution under tight owned-token capacity.
It covers authored and compiler-owned cases, borrow followed by own, dynamic
parameters/results/calls, repeated entry, inactive cases, invalid carriers,
payload-free conditional cases, exact-once cleanup, failure settlement, the
concrete authored-generic extension, the exact two-owned profile, and exact
`Result<Bytes, Bytes>` / owned postfix `?` behavior described above. The
implemented release corpus is **HOSTED GREEN** for v0.4.0. Mixed/general,
nested, generic-function and public-ABI propagation remain closed; release CI
does not widen this bounded ownership contract.
