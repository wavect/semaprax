# Owned Bounded Vec v2

Audience: language users and compiler contributors.

Status: implemented additive owned-payload profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
V2 adds owned `Bytes` payloads to [scalar Vec v1](OWNED-BOUNDED-VEC-V1.md)
without changing its frozen contract. The separate
[Owning Iterator Payloads v2](OWNING-ITERATOR-PAYLOADS-V2.md) owns consuming
traversal.

## Owned operations

The compiler nominal `core.vec` admits `Vec<Bytes>` for these explicit calls:

| Operation | Parameters | Result |
| --- | --- | --- |
| `vec_with_capacity<Bytes>` | `usize` capacity | own `Vec<Bytes>` |
| `vec_push<Bytes>` | own vector, own Bytes | own next vector |
| `vec_len<Bytes>` | borrowed vector | `usize` |
| `vec_capacity<Bytes>` | borrowed vector | `usize` |
| `vec_reserve_exact<Bytes>` | own vector, `usize` additional | own next vector |
| `vec_set<Bytes>` | own vector, `usize` index, own Bytes | own next vector |
| `vec_clear<Bytes>` | own vector | own next vector |

All existing operation identities and `semaprax.vec.v1` status codes are
retained. `vec_get<Bytes>` is rejected: returning an owning payload from a
borrowed vector would require a clone or a separately specified borrowed view.
Traversal through the scalar `for` profile remains closed for these payloads.

Arguments evaluate left to right. Push and set stage both the vector and the
new Bytes owner. A full push, out-of-range set, or failed reserve selects its
existing status before the canonical owner commit. Ordinary failure cleanup
therefore settles every still-staged owner, including a newly produced Bytes
argument. Successful operations transfer the declared owners together and
publish one next vector generation.

Set drops the replaced Bytes exactly once. Clear drops initialized payloads in
index order, then sets length to zero while retaining capacity. Lexical vector
cleanup drops all initialized payloads in index order, then releases backing
storage. Reserve moves initialized Bytes carriers into replacement storage
without copying the owned byte buffers. Empty and uninitialized slots carry no
payload finalizer.

Capacity remains bounded by 8,192 elements. The additive profile charges 16
bytes per payload carrier, at most 131,072 bytes, independently of the bounded
byte buffers those carriers own. The scalar profile keeps its existing
8-byte charge. Push has no implicit growth; reserve uses
`max(old_capacity, length + additional)` with overflow and bounds checked.

## Binding and hosts

Prelude v6 extends the frozen v5 contract. Its exact bytes live in
`tests/fixtures/prelude-v6.contract`, with SHA-256
`924f67b773e3dc4d26b3891fe2415b6e567842a2c07b02c8eae55ae5467c56c4`.
Canonical source, graph and semantic workspace bindings select that contract
before lowering. A later source using an earlier prelude cannot downgrade it.

Core Wasm selects explicit `spx_vec_*_v2` imports for all vector operations in
a program using this profile. Tag 9 denotes an owned Bytes payload. The v2
host must retain the existing scalar tag meanings, transfer payload handles
only after success, reject copying tag 9, and recursively drop initialized
Bytes handles. A host providing only unversioned imports fails to link.

## A vector of a variant

A `Vec` stores a declared variant without type parameters whose every payload
is a Copy scalar (#3055). It uses the rows of words of a vector of flat Copy
records: one row is the case and then one word for each payload of each case,
in the order of the declaration, at most 8 words, so at most 7 payloads over
all cases. The variant needs no written `@id`. The element limit is the scalar
limit of a vector divided by the width of the row, as for a record.

`vec_with_capacity`, `vec_push`, `vec_pop`, `vec_len`, `vec_capacity`,
`vec_get`, `vec_set`, `vec_reserve_exact` and `vec_clear` apply, with the
statuses of `semaprax.vec.v1`, and so do `v.push(x)`, `v[i]`, `v[i] = x`,
`match v[i] { … }`, `for x in v` and a list literal of cases. A variant has no
order and no field to choose by: `vec_sort`, `vec_sort_by`, `vec_unique_by` and
the update of one field are refused with `SPX-T281`. A variant with a `string`,
a `Bytes`, a record, a node of a recursive variant or a type argument, and
`Result`, are not stored; the help of `SPX-T281` names the record to store
instead. `Option<S>` of a Copy scalar `S` is the one instance of a variant with
a type parameter that is stored: its row is the case and the value, two words,
and `[None; n]` fills a declared `Vec<Option<S>>`.

A payload that names the variant itself is a node of
[Recursive Variants v1](RECURSIVE-VARIANTS-V1.md) and one word of the row, the
address of the node: `variant Tree { Leaf { value: i64 }, Node { left: Tree,
right: Tree } }` has a row of four words. A node lives until the call of the
host returns, so a row never outlives what it refers to, and storing or reading
a row makes no node. A recursive variant with a text, or with a node of another
variant, is not stored. The interpreter keeps the value; native C11 writes and reads
the row by case; the web package moves the tag and the bytes of every payload.

## Evidence and remaining scope

The focused selectors are `owned_bytes_vec` in the library harness,
`owned_vec_bytes` in the owned-data harness, and `owned_vec_bytes_workspace`
in the workspace harness. Their assertions cover exact ownership, canonical
round-trip, frozen contract bytes, wrong-prelude graph rejection, ProgramRoot
replay, repeated mutation, contract and allocation failure, and balanced
native allocations and Wasm handles. Runtime cases also cover private function
composition, mixed scalar and owned vectors, and mutable same-owner replacement.
The implemented corpus has hosted-green v0.4.0 evidence; earlier local results
remain historical witnesses.

The scalar `std.collections` aliases and public descriptors remain frozen.
This tranche does not supply a public generic ABI, broader generic function
substitutions, other owned payload types, pop/removal, regions, arenas or shared
ownership. Consuming Bytes traversal is the implemented Iterator Payloads v2
extension; callbacks, closures and adapters likewise retain their separate
owning profiles. Their existence does not widen the operations in this document
or complete the full language and library goal.
