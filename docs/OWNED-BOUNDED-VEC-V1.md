# Owned Bounded Vec v1

Audience: language users, standard-library authors, and compiler contributors.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
This contract admits an internal `Vec<T>` with explicit Copy-scalar elements.
It defines no public aggregate ABI or Iterator. The separate
[owned Bytes profile](OWNED-BOUNDED-VEC-V2.md) shares the release evidence baseline.

The separate [for-traversal contract](OWNED-BOUNDED-VEC-FOR-TRAVERSAL-V1.md)
adds `for item in values { body }` for a simple immutable binding of this
profile. Its resolver lowers to existing len/get/while HIR; it adds no operation,
prelude version, backend primitive, standard-library declaration, or ABI.

## Exact profile

`Vec<T>` is the compiler-owned nominal type with stable identity `core.vec`.
`T` is exactly one of `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, or
`bool`. Type inference, `Bytes`, `String`, authored aggregates, variants,
resources, nested vectors, and nonconcrete element types are rejected by this
v1 profile. The additive [generic compiler collection profile](GENERIC-COMPILER-COLLECTIONS-V1.md)
admits a scoped type parameter inside private function templates only after
independently validating every concrete Copy substitution. It preserves this
runtime profile and public ABI boundary.

The additive [Copy Scalar Sort v1](COPY-SCALAR-SORT-V1.md) authors
`vec_sort<T>` over this scalar representation, with separate pending
verification and an optional Wasm host import.

The additive [Copy Record Collections v1](COPY-RECORD-COLLECTIONS-V1.md) defines
a separate bounded nominal element profile with pending qualification; the
scalar-only v1 shape and public/profile boundaries above remain frozen.

The compiler-owned operations are:

| Source | Stable identity | Signature |
| --- | --- | --- |
| `vec_with_capacity` | `core.vec.with-capacity` | `<T>(capacity: usize) -> Vec<T>` |
| `vec_push` | `core.vec.push` | `<T>(values: own Vec<T>, value: T) -> Vec<T>` |
| `vec_len` | `core.vec.len` | `<T>(values: borrow Vec<T>) -> usize` |
| `vec_capacity` | `core.vec.capacity` | `<T>(values: borrow Vec<T>) -> usize` |
| `vec_get` | `core.vec.get` | `<T>(values: borrow Vec<T>, index: usize) -> T` |
| `vec_reserve_exact` | `core.vec.reserve-exact` | `<T>(values: own Vec<T>, additional: usize) -> Vec<T>` |
| `vec_set` | `core.vec.set` | `<T>(values: own Vec<T>, index: usize, value: T) -> Vec<T>` |
| `vec_clear` | `core.vec.clear` | `<T>(values: own Vec<T>) -> Vec<T>` |

The frozen `semaprax.prelude.v2` contract remains the original five-operation
Vec surface byte for byte. A program selects additive
`semaprax.prelude.v3` only when it uses `vec_reserve_exact`, `vec_set`, or
`vec_clear` (directly or through an authenticated wrapper); v3 adds exactly
those declarations and their status facts. Programs using only the original
five operations and none of the three newly reserved intrinsic names or
identities retain their previous prelude binding bytes and digests.

Every call spells its one type argument explicitly. `vec_with_capacity` accepts
any `usize` expression. A literal greater than the [limit](#how-much-a-vector-holds)
is rejected statically (`SPX-T282`); a dynamic value greater than it selects
sticky `semaprax.vec.v1` code 3. The target-neutral capacity charge is eight
bytes per element. `vec_push`
requires `vec_len(values) < vec_capacity(values)`. `vec_reserve_exact` sets
capacity to `max(old_capacity, vec_len(values) + additional)` without changing
length or initialized elements. The resulting capacity has the same limit;
overflow or a larger requested result selects code 3. `vec_get` and
`vec_set` require `index < vec_len(values)` and reuse code 2 on failure.
`vec_clear` sets length to zero and retains capacity. Target runtimes recheck
these invariants.

Dynamic failures are sticky in domain `semaprax.vec.v1`: code 1 is push at
full capacity, code 2 is get or set outside the initialized length, and code 3
is an observable construction or reserve allocation failure. Cleanup cannot
replace the selected status.

### How much a vector holds

This table owns the limits of every vector, the same on the interpreter, native
C11 and the web (`src/vec_ops.rs`). A record counts its fields, so a record of
three `i64` has room for 5592405 rows, and one of two texts for 524288.

| Element | Most elements |
| --- | --- |
| Copy scalar | 16777216 |
| record of Copy scalars | 16777216 scalars over all fields |
| `string` | 1048576 |
| record with a `string` | 1048576 texts and 16777216 scalars over all fields |
| `Bytes`, `Vec<S>` | 8192 |
| record with a `Bytes` | 8192 scalars, and 8192 texts and byte strings, over all fields |
| items of a list literal | 8192 |

Memory may end before the limit does. A vector that the host has no memory for
is code 3 on every engine, not an abort. On the web, module memory holds vectors
of up to 16 MiB and the host the larger ones, which may have room for 33554432
elements together; all texts of one run have 64 MiB. The interpreter also
counts steps: a loop of a million pushes needs `--max-steps`.

The prelude contract and the layout identities still name 8192, the bound that
every conforming host has to provide.

## Length of the provisional result

A function returning a concrete Copy-scalar `Vec<T>` may use
`vec_len<T>(result)` in an `ensures` expression. For example, the
[merge fixture](../benchmarks/cross-language-v1/kodo/collections_spx/v020.spx)
compares its output length with the sum of the two borrowed input lengths.
A consumed input needs a separate length captured before transfer.

Only the direct shared length query on this provisional result is admitted.
The source checker retains `SPX-O118` for `vec_capacity<T>(result)`. The
resolved validator rejects forged operations even if their type and loan
shape would match. The existing graph records `core.vec.len` and the result
slot as the place root. The query neither consumes the result nor changes
publication order. A false clause selects `semaprax.contract.v1` code 2,
discards the provisional vector and leaves caller output untouched.

Run `cargo test --locked -p semaprax --test owned_data -- vec_result_length --test-threads=1`
for source controls, hostile HIR, canonical graph round-trip, interpreter,
native settlement and Core Wasm handle checks.

## Ownership and mutation

A vector is one non-Copy owner regardless of its element count. Its Copy
elements add no child finalizers. `vec_push`, `vec_reserve_exact`, `vec_set`,
and `vec_clear` consume that owner and return its next generation. Push adds one
initialized element, reserve may replace the backing allocation while
preserving initialized elements, set replaces one Copy element, and clear
forgets all initialized Copy elements while retaining capacity. None duplicates
the carrier.

The first loop-carried profile is exact: a mutable vector is initialized once
outside one bounded `while`, the body assigns that same binding exactly once
from `vec_push<T>(binding, value)`, and no borrow or other use of the vector
crosses the assignment. The right-hand side evaluates before publication. At
the call commit the old binding transfers to staged argument storage; success
transfers the returned owner into the next binding generation. Failure before
commit leaves the old owner live, and every exit after commit settles whichever
single generation is live. General owned assignment remains rejected.

`vec_len`, `vec_capacity`, and `vec_get` borrow synchronously. Their loans do
not escape the call. Binding assignment while any other lexical loan is live is
rejected.

## Standard-library surface

The alloc-tier `std.collections` package authors exactly eight authenticated
transparent aliases:

| Stable identity | Intrinsic |
| --- | --- |
| `std.collections.vec.with-capacity` | `core.vec.with-capacity` |
| `std.collections.vec.push` | `core.vec.push` |
| `std.collections.vec.len` | `core.vec.len` |
| `std.collections.vec.capacity` | `core.vec.capacity` |
| `std.collections.vec.get` | `core.vec.get` |
| `std.collections.vec.reserve-exact` | `core.vec.reserve-exact` |
| `std.collections.vec.set` | `core.vec.set` |
| `std.collections.vec.clear` | `core.vec.clear` |

Each wrapper forwards only its own explicitly supplied type parameter and
preserves the intrinsic operation and status identity in HIR and Graph. The
package conformance source instantiates all eight aliases for every admitted
Copy scalar. The package exports no public ABI; ordinary authored generic
functions still cannot stand in for these authenticated aliases.

## Current gate and promotion evidence

The implemented release corpus is **HOSTED GREEN**. Its maintained checks cover:

- canonical source and Graph projection plus exact HIR nominal, operation, type
  argument, ownership, and materialized-wrapper identities for all eight Copy
  scalars;
- stable rejection of inference, missing/surplus arguments, statically
  oversized literal capacity, unsupported element types, nested vectors, forged
  intrinsic identities, and broader owned assignment;
- independent cleanup replay for construction, push, loop-carried replacement,
  precondition failure, postcondition failure, and hostile transition/order/
  liveness mutations;
- repeated interpreter, native C11 O0/O2, and Core-Wasm execution for empty,
  full, push/get/len/capacity, exact reserve, set, clear, loop-carried growth,
  and exact failures, with no shallow owner copy and exact observed capacities;
- canonical-source/HIR evidence for bounded `for` traversal over every Copy
  scalar, plus empty, singleton, multi-element, full-capacity, repeated re-entry,
  and body-failure execution on the interpreter, native C11 O0/O2, and Core-Wasm;
- frozen prelude-v1/v2 contract bytes and digests, plus native and Core-Wasm
  reachability checks proving legacy Vec source does not emit v3 helpers;
- the `std.collections` manifest, scalar-result example, eight-scalar conformance
  source, bundled dependency entry, closed package metadata, Project/package
  selectors, and byte-exact generated catalogs; and
- the committed `examples/vector-stats-project` accumulate-and-filter example
  project, whose entry and conformance modules both return `0` on those same
  three engines and whose accumulating function is driven at seven element
  counts and three thresholds, so the loop-carried profile is exercised from
  committed source rather than from a hand-built plan.

Historical focused local executions remain witnesses of their original runs.
The broader collection module stays Partial because its full functionality and
public support are not supplied by this bounded vector profile.

## Nonclaims

This v1 profile supplies no `pop`, insertion, removal, implicit or amortized
growth, shrink, owned element, general iterator interface, escaping borrow,
mutable reference, public Project/FFI/WIT/Component representation, or production
support. `std.iter` remains absent pending its independent library contract.
A generated Web package (`build --target web`) supplies the `env.spx_vec_*`
imports of this profile and of owned-leaf vectors such as `Vec<string>`; the
[scalar export Wasm rule](WASM-SCALAR-EXPORTS-V1.md#wasm-and-binding-abi) lists
the vector shapes it refuses.

Owned Bytes vectors, [consuming iterators](OWNING-ITERATORS-V1.md),
[iterator loops](OWNING-ITERATOR-LOOPS-V1.md),
[function values](FUNCTION-VALUES-V2.md), [closures](CLOSURES-V2.md), and
[generic iterator operations](GENERIC-ITERATOR-OPERATIONS-V1.md) are implemented
additive profiles, not missing v0.4.0 functionality or behavior silently added
to this scalar contract. [Owned Bounded Box v1](OWNED-BOUNDED-BOX-V1.md)
owns the separate narrow `std.mem` allocation slice.
