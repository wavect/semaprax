# Portable Indexed Byte Data v1

Audience: language users, tool authors, and compiler contributors.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

This first bounded Useful Data profile adds a target-independent index scalar,
fixed byte arrays, uniquely owned buffers, non-escaping borrowed slices, and
total indexed reads. It builds on checked scalars, ownership, explicit mutation,
bounded `while`, owned `string`, and borrowed `str`. It adds no parallel
evaluator, ownership system, cleanup authority, or project builder.

## Source contract

The exact new source types are:

```text
usize
[u8; N]
Bytes
Slice<u8>
```

`usize` is a checked unsigned 64-bit semantic integer on every target. It is
not Rust `usize`, C `size_t`, a pointer-width integer, or a Wasm memory offset.
Its range is exactly `0..=18446744073709551615`. Decimal literals use the
mandatory `usize` suffix, for example `0usize` and `65536usize`; a negative
literal is invalid. Canonical formatting removes redundant leading zeroes and
retains the suffix. Checked `+`, `-`, `*`, `/`, and `%`, equality, ordering,
immutable bindings, `let mut`, and assignment follow the existing scalar
evaluation and sticky-arithmetic-failure rules. Native lowers the value to
`uint64_t`; Wasm lowers it to `i64` whose bits are interpreted unsigned for
arithmetic and comparisons. Conversion to a physical address or Wasm `i32`
offset is never implicit and occurs only after a checked length/range proof.

Native C can reduce `(acc + (word % k)) % m` with either order of the
addends when the moduli are positive literals, `k <= m`, `m` is not a
power of two and doubling `m` fits. It evaluates the operands in source
order and checks the addition before testing the sum. Below `2 * m`
it subtracts `m` once if needed. Other sums use ordinary remainder.
An overflowing addition still fails even when the mathematical remainder
would fit.

`[u8; N]` is a fixed-size, inline, Copy array. `N` is a canonical unsigned
decimal source constant in `0..=65536`; it is part of the type identity.
Array literals are either an explicit byte inventory such as
`[1u8, 2u8, 0u8]` or a repeat form such as `[0u8; 32]`. The explicit inventory
determines `N`, including `[]` as `[u8; 0]`; the repeat count must satisfy the
same bound. Elements must be exactly `u8`; there is no integer coercion. The
sum of inline array payload bytes in one function's parameters, locals,
temporaries, and result staging must not exceed 65,536 bytes. Arrays may use
the existing checked Copy aggregate machinery, including record fields, only
when that cumulative bound and every existing aggregate bound hold. They are
not admitted as generic arguments, variant payloads, imports, callbacks, or
public ABI values in v1.

Inline storage accounting is over canonical HIR storage slots, not backend
allocations. Parameters, bindings, required expression/call staging, and the
provisional result are distinct slots. A direct array literal initializer is
materialized into its destination and is not also counted as a separate
temporary. Every executable root also has a 65,536-byte **active-array
call-path budget**. This deterministic semantic over-approximation
checked-sums sequential calls, takes the maximum of alternatives, and counts
caller call staging and callee parameters separately. Any call-graph cycle
from which nonzero array storage is reachable is rejected. The rule is
target-independent so a backend stack model cannot silently narrow the
admitted language.

`Bytes` is a uniquely owned, immutable byte buffer with an exact length in
`0..=131072`. It is non-Copy and NUL-safe. Moving it invalidates the source;
dropping it releases its payload exactly once. It may be passed or returned by
ordinary internal monomorphic functions, but v1 forbids storing it in records,
variants, generic instances, imported signatures, callbacks, async state, or
public target signatures. There is no capacity distinct from length, mutation,
append, reserve, reallocation, implicit UTF-8 interpretation, or implicit
conversion to `string`.

`Slice<u8>` is an immutable borrowed view carrying a root identity, checked
offset, and checked length. It is admitted as an explicit `borrow Slice<u8>`
parameter, as a local compiler-proven view of a live `Bytes`, fixed array,
`str`, or another byte slice, and nowhere else. It is non-owning and
cleanup-inert. It cannot be returned by an ordinary function, stored in an
aggregate, imported, exported as an owned value, moved into an owning
parameter, retained by a callback, cross an async suspension, or be
constructed from integer or pointer values. Compiler-owned view intrinsics
are the only apparent slice-returning declarations and must attach the
authenticated origin in HIR rather than behave as ordinary arbitrary-return
calls.

The exact compiler-owned operations and reserved identities are:

| Source operation | Stable identity | Semantic signature |
| --- | --- | --- |
| `byte_len` | `core.bytes.len` | `(value: borrow Slice<u8>) -> usize` |
| `byte_get` | `core.bytes.get` | `(value: borrow Slice<u8>, index: usize) -> Option<u8>` |
| `bytes_copy` | `core.bytes.copy` | `(value: borrow Slice<u8>) -> Bytes` |
| `bytes_as_slice` | `core.bytes.as-slice` | `(value: borrow Bytes) -> Slice<u8>` |
| `array_as_slice` | `core.array-u8.as-slice` | `(value: borrow [u8; N]) -> Slice<u8>` |
| `str_as_bytes` | `core.str.as-bytes` | `(value: borrow str) -> Slice<u8>` |

`array_as_slice` is compiler-polymorphic only in the authenticated constant
`N`; it does not introduce user-visible const generics. The operation table is
closed, names are reserved, and calls project as compiler-owned calls plus the
authenticated view facts described below. There are no methods or subscript
syntax in v1.

`byte_get` is total. It returns `Some(value[index])` exactly when
`index < byte_len(value)` and `None` otherwise, including for `usize::MAX`.
It never emits an unchecked C load, a Wasm out-of-bounds access, a trap, a
sentinel byte, an arithmetic failure, or a new bounds-status domain. The
result is an ordinary Copy `Option<u8>`: a local binding may name it
(`let b: Option<u8> = byte_get(view, 0usize);`, likewise `str_byte_at`), and
constructors and signatures may use the same type.

### Bounded little-endian word reads

Status: Additive profile qualified locally; current-head CI remains pending.

The additive compiler-owned `byte_read_le` operation has stable identity
`core.bytes.read-le` and signature
`(value: borrow Slice<u8>, index: usize, width: usize) -> Option<usize>`.
It returns `Some` containing the unsigned little-endian word when `width` is
in `1..=8` and all selected bytes exist. Unused high bytes are zero. Every
other input returns `None`, including zero width, oversized width, and
`usize::MAX` indices. Bounds use subtraction after checking `index <= length`,
so an overflowing end index cannot authorize a read. All 64 bits are retained;
there is no signed conversion or sentinel value.

The operation borrows the current authenticated view and does not allocate a
byte buffer or transfer ownership. Native code checks the current view before
reading. Hosted C with known little-endian byte order, at least 64-bit
`size_t` and exact 16-, 32- and 64-bit unsigned types may copy exactly 2,
4 or 8 bytes into the low end of a zeroed word with `memcpy`. The start
need not be aligned. All other cases retain scalar assembly after the
same bounds check. Core-Wasm uses the existing byte host operations
and adds no host ABI.
The exact compiler-owned `Option<usize>` result has ordinary Copy metadata and
layout. This addition does not widen public export signatures. The cross-backend regression compares dynamic
widths and indices, empty and derived views, and high-bit words against an
independent scalar byte loop.

Public Useful Data Export v1 admits this word option only as the immediate
scrutinee of a by-value match on the verified compiler operation. The two
unguarded arms must name the exact prelude `Some` (binding its value) and
`None` cases in either order. The match produces `bool`, `i64`, `u8` or
`usize` internally. Arguments and arm bodies still undergo ordinary profile
checks, including nested matches in `std.bytes`. Storing the option, passing
or returning it, constructing it separately, or substituting a wildcard
remains outside the profile. Public parameters, results, scratch and status
rules and command profiles are unchanged.

`byte_zero_prefix(value: borrow Slice<u8>) -> usize`, with stable identity
`core.bytes.zero-prefix`, returns the number of leading zero bytes. It returns
zero for an empty view and the view length for an all-zero view. The scan stops
at the first nonzero byte; it never reads beyond that byte or the current view.
It borrows the authenticated view, allocates no byte buffer, and uses the
existing byte host operations in Core-Wasm. The standard-library pattern
validator passes only its already funded header window to this operation and
retains its original per-byte work charges and first-invalid-byte diagnostic.

`byte_prefix_class(value: borrow Slice<u8>, index: usize, limit: usize,
low: u8, high: u8, stop1: u8, stop2: u8) -> usize`, with stable identity
`core.bytes.prefix-class`, counts contiguous bytes in the inclusive `low..=high`
class, excluding either stop byte. It stops at the first mismatch, the limit,
or the view end. An index at or beyond the end, zero limit or reversed class
returns zero. Bounds never form an overflowing end index. Every backend
validates the current borrowed view, including empty scans; no byte buffer,
ownership transfer or host ABI is added. An independent scalar oracle covers
all 256 byte values, MAX indices/limits, reversed classes, arrays, derived views
and owned buffers on the interpreter, native O0/O2 and Core-Wasm.

Indexed Byte Loop v2 permits this exact compiler-owned `Option<u8>` result to
be matched inside bounded `while` conditions and bodies. The match must be
exhaustive and guard-free with exact `Some { value: u8 }` and `None {}` cases,
and every arm result remains a Copy scalar. This is an immutable read-only
widening: `byte_len`, `byte_get` and the additive bounded read-only kernels
`byte_read_le`, `byte_zero_prefix` and `byte_prefix_class` are admitted in a
loop. A slice view used as loop-carried state must already exist. The
general indexed-byte profile still rejects `bytes_copy`, arbitrary view
construction, owned values, general variants, effects, imports, and
cleanup-bearing work. [Owned String Loops v2](OWNED-STRING-LOOPS-V2.md#immutable-input-and-borrowed-views-590)
adds the narrow exception for local `string_as_str(named_string)` and
`str_as_bytes(named_str)` views created and consumed within one loop body;
ordinary provenance, loans, and owner cleanup remain required. A dynamic index
at or beyond the slice length selects `None` through
the same target-independent semantics as a straight-line read.
[Owned String Loops v2](OWNED-STRING-LOOPS-V2.md) subsequently widens the
match surface to Copy scrutinees with ordinary guards and exhaustiveness;
the byte-operation identity and ownership checks remain unchanged.

`bytes_copy` copies the exact byte sequence, including embedded NUL and bytes
that are not valid UTF-8. It never aliases its input. `str_as_bytes` preserves
the already validated UTF-8 byte sequence and the original invocation root;
it does not allocate or authorize a reverse byte-to-text conversion.

## Ownership, provenance, and borrowing

Each admitted slice has a compiler-authenticated provenance fact:

```text
root identity + root kind + root length + offset + length
```

Static HIR represents an ordinary slice parameter as the symbolic root kind
`function_parameter`; an internal call substitutes the argument's existing
root rather than minting or recharging a root. Only a concrete host entry
materializes such a symbolic root as external invocation input. Derived views
use the concrete root kinds owned `Bytes`, fixed array storage, or borrowed
`str`. A subview must retain the same root.
The verifier and hostile-HIR validator independently prove
`offset <= root_length` and `length <= root_length - offset`; they never prove
range validity by unchecked `offset + length`. Zero-length views are valid at
the end of a root and are normalized without dereferencing a pointer.

HIR records view creation as an explicit, non-consuming borrow of an exact
named storage place. `bytes_as_slice` and `array_as_slice` cannot borrow a
temporary in v1; an owned buffer or array must first be bound to a name so its
cleanup lifetime is unambiguous. Slice-producing expressions and value aliases
have separate authenticated provenance entries. The hostile-HIR validator
independently reconstructs both tables rather than trusting attached facts.

External roots are charged once when admitted. Forwarding, local aliases,
array views, `bytes_as_slice`, `str_as_bytes`, and future subviews of an
already admitted root do not recharge their bytes. Distinct external
parameter positions are distinct roots even if a host passes the same address
or JavaScript object twice. Borrowed `str` and `Slice<u8>` parameters share
one counter: one invocation admits at most 65,536 cumulative external root
bytes across both carrier kinds.

The native entry guard uses the actual runtime call depth before entering the
function. The first private helper with borrowed parameters is not an external
entry merely because its caller had no borrowed parameters. In particular,
an internally created owned buffer retains its existing 131,072-byte bound
when forwarded to such a helper. Borrowed-frame depth still tracks balanced
entry and cleanup; it does not establish foreign-input authority. Byte reads
likewise validate the existing internal view against its 131,072-byte capacity,
including any selected stream epoch, after the separate external entry guard.
They do not reapply the 65,536-byte foreign-root limit to an internal view.
The focused OPT-726 gates passed a zero-argument caller that forwards a full
131,072-byte owned buffer on the interpreter, native C11 O0/O2 and strict
Core Wasm. Native controls admitted exactly 65,536 external bytes as a
single Slice and as mixed Str/Slice roots, and preserved distinct individual
and cumulative diagnostics at one byte over. Success and selected-failure
reentry settled the existing owners. A full escaped 264-by-64 decoded-byte
request passed the private owned-buffer route with the original raw-input
and foreign-root contracts.

The exact source composition
`str_as_bytes(string_as_str(owner))` is also admitted when `owner` is one
available, unprojected named owning `string`. Resolution fuses this pair into
one compiler-authenticated `core.str.as-bytes` view rooted at that String;
its provenance kind is `owned_string`, and its root length is the String's
UTF-8 byte length. This fused HIR shape is accepted only for that operation,
that root type, and an empty projection. Direct `str_as_bytes(owner)`, a
literal, a call result, a projected String, or any other composed borrow
remains rejected. The resulting `Slice<u8>` is immutable and non-escaping,
and its ordinary SliceView loan keeps the String owner unavailable for move
or mutation until the slice's last use. View construction remains outside
loops; bind the resulting slice before a loop that reads it. The source
signature of `str_as_bytes` and all byte-operation identities are unchanged.

Borrowing is shared and immutable. A live `Slice<u8>` derived from `Bytes`
prevents that owner from being moved or dropped. V1 uses conservative lexical
lifetimes: the restriction lasts until the end of the block that owns the
slice binding, rather than relying on inferred last use. A view derived from
an array similarly prevents replacement of its storage for the lexical
borrow. Branch joins retain the most restrictive live-borrow state. No
mutable borrow, shared mutation, reference identity comparison, reborrowing
across tasks, callback retention, or async lifetime is admitted.

`Bytes` is one owned cleanup leaf. Evaluation remains left-to-right. A call
stages owned arguments in caller-owned epochs and transfers them only at the
existing atomic call commit. Failure is sticky; cleanup may not replace it.
An owned byte result is staged, checked against postconditions, and published
only after non-result cleanup, exactly like every existing owned result.
Its reserved lifecycle identity is `core.bytes.drop`. Type facts remain
`copy=false`, `contains_resource=false`, and `needs_drop=true`; `Bytes` is not
misclassified as a user resource merely to obtain cleanup behavior.

## Allocation and capacity contract

Every byte length and budget calculation uses checked arithmetic. The exact
v1 bounds are:

- 65,536 cumulative external root bytes per invocation;
- 65,536 bytes per fixed array;
- 131,072 bytes per owned `Bytes` payload;
- 65,536 cumulative inline fixed-array bytes per function frame;
- 32 allocation-producing owned-byte sites on any executable call path;
- 2,097,152 maximum source-derived owned-byte payload bytes on any such path.

The same checked analysis authenticates the active-array call-path budget
described above. Its per-function and per-root summaries are target-neutral
compiler facts and Graph v17 serializes them.

The executable closure containing `bytes_copy` must be acyclic. An
allocation-producing operation is forbidden in an ordinary `while` body or
condition, and direct or mutual recursion reaching one is rejected before emission.
The later [Finite owned-record discard loops v1](FINITE-OWNED-RECORD-DISCARD-LOOPS-V1.md)
profile admits only its independently reconstructed exact finite body, multiplying
that body's complete demand by the proved literal bound under these unchanged
site and payload limits. It does not widen the general indexed-byte loop profile;
allocating conditions, unproved loops and recursive allocation closures remain
refused. The
compiler computes the conservative maximum across branches and the sum across
calls; it does not trust a backend counter. This ensures the semantic bound
cannot be exhausted dynamically by a loop and avoids inventing a recoverable
result for physical allocator exhaustion.

After all semantic bounds have passed, physical allocation failure is an
invariant fail-stop, matching the existing owned-string policy; it is not
reported as `None`, an arithmetic error, or partial success. No backend may
weaken a semantic capacity bound because more host memory is available.

## HIR, Graph, layout, and cleanup authority

HIR has distinct type variants for `usize`, `[u8; N]`, `Bytes`, and
`Slice<u8>`. A slice-producing expression records its exact origin and range;
a generic pointer/length pair is not sufficient HIR evidence. Type facts mark
`usize` and `[u8; N]` Copy, `Bytes` uniquely owned/non-Copy, and `Slice<u8>`
borrowed/non-storable/non-droppable.

`byte_range` also accepts the exact inline source
`bytes_as_slice(named_owner)` for a live, unprojected owned `Bytes` root.
Independent HIR validation authenticates that operation, root type, ownership,
and current availability. An immutable local derived from this range retains
that same symbolic owner provenance, and a borrowed call receives the same
root loan. Existing named-slice ranges retain their prior admission; arbitrary
slice-producing calls, temporary owners, inline array/String views, projected
inline roots, and recursive inline ranges remain refused. Ordinary while
bodies retain their existing named-slice rule. No carrier, cap, or graph schema
changes, and canonical source keeps the explicit composed operations.

On Core Wasm a range descriptor is authenticated against one private tuple per
`byte_range` site. A function that can reach itself saves the tuples of its own
sites on entry and restores them on every exit. It also validates each range it
received as a parameter against the caller's tuple and moves it to a site of its
own frame before it creates a range. Recursion over ranges therefore keeps every
live range valid; other functions are emitted unchanged.

Graph v17 is mandatory if the reachable resolved program contains any of the
four new types, an array literal, a byte-data operation, or a byte-slice
provenance fact. V17 serializes `N`, root kind and identity, offset/length
expression identities, operation identity, ownership facts, and all exact
limits. V17 has precedence over the existing v16 refutable-match and v15
bounded-while schemas. Programs without byte-data facts select the same Graph
v10-v16 version as before and retain byte-identical Graph JSON and revision
digests.

The exact fused composition `str_as_bytes(string_as_str(owner))` introduces
the closed `owned_string` root-kind value into that existing provenance
projection. It selects Graph v71, which carries the prior selected graph
payload unchanged and identifies this additional root-kind vocabulary in the
top-level schema. Programs without this composition retain their existing
Graph v10-v70 selection and bytes, including Graph v17 for the earlier byte
data profile. Consumers must reject relabeling a v71 graph as v17 or an older
schema.

Native64 and Wasm32 internal fixed-array layouts both have size `N` and
alignment 1. Their layout identity and digest include the element identity
and `N`. `usize` has size/alignment 8/8 on Native64 and is an `i64` Wasm value;
its semantic range is identical on both. `Bytes` and `Slice<u8>` are not
admitted as ordinary aggregate fields, so this profile makes no stable
aggregate layout claim for them.

CleanupPlan v2/v3 may remain selected only if their existing generic
initialize, transfer, call-commit, finalize, stage-result, and publish
transitions express `Bytes` without changing the meaning of any transition.
The canonical builder and independent replay must derive the same byte-buffer
slot, liveness, transfer, and reverse-order drop facts from core HIR. If any
new transition, edge condition, failure producer, or reinterpretation is
needed, the implementation must add CleanupPlan v4 and select it only for the
new profile. Backend-local shadow cleanup or a trusted attached plan is never
an alternative.

## Native representation

The target-independent native carriers are conceptually:

```c
struct spx_slice_u8_v1 {
    const uint8_t *ptr;
    uint64_t len;
};

struct spx_bytes_v1 {
    uint8_t *ptr;
    uint64_t len;
};
```

An empty value is normalized to `ptr == NULL && len == 0`. A non-empty value
requires a non-null pointer. Root admission checks the exact cumulative bound
before the target function begins; derived views check subtraction-based
ranges before pointer arithmetic. C cannot authenticate an arbitrary non-null
pointer, so the host remains responsible for providing readable storage for
the complete admitted external range. The compiler never calls `strlen`,
`strcmp`, or the owned-string runtime for bytes.

`Bytes` allocation reserves exactly `len` bytes, with no hidden terminator or
spare capacity. Drop accepts the normalized empty representation and frees
each non-empty allocation exactly once. V1 public native exports accept
borrowed slice carriers and return only scalar/`usize` results; owned-byte
return ABI, cross-allocator transfer, and public destroy functions remain
closed.

## Wasm and JavaScript representation

Raw public Wasm slice parameters are `(i32 offset, i32 length)` and internal
calls may use one packed `i64` view only after both halves have been validated.
`usize` remains a semantic `i64`; conversion to memory offsets checks the
value before narrowing. The public adapter checks every range against the
declared public scratch region and enforces the 65,536-byte cumulative root
bound before calling the target. Zero-length ranges are accepted only at a
valid boundary. Memory is fixed for the profile; guest code and generated
runtime do not call `memory.grow`.

Owned byte buffers use a compiler-owned, quota-bound handle arena supplied by
the deterministic generated JavaScript runtime. `bytes_copy` snapshots the
validated guest bytes into a fresh `Uint8Array`; handles are never addresses,
zero is invalid, stale generations reject, and cleanup removes the exact live
entry. The arena enforces the same statically authenticated allocation-site
and payload bounds: 65,536 bytes for a plain external root and 131,072 bytes
for an owned handle or its derived range. This runtime is an explicit required compiler import, not
ambient host or network authority. Raw Core-Wasm consumers must provide the
same contract; only the generated package is claimed by v1.

An internal slice carrier is packed exactly as
`((root_word as u64) << 32) | length_u32`. A clear root-word high bit denotes
an authenticated fixed-memory offset; a set high bit denotes an arena token
whose remaining 31 bits are nonzero. Tokens are issued monotonically, are
never reused within one runtime instance, and fail-stop before `0x80000000`
would be exhausted. Every arena import authenticates the exact `(token,
length)` pair and rejects stale or already-dropped tokens. Even empty `Bytes`
owns a nonzero token and arena entry; only a zero-length fixed array normalizes
to root word zero and length zero.

The additive project profile is named `useful-data.v1`. Its selected exports
may accept `borrow Slice<u8>` and return `i64`, `bool`, or `usize`; owned bytes,
arrays, aggregates, effects, imports, callbacks, and async remain outside the
public profile. Generated TypeScript uses `Uint8Array` inputs and `bigint` for
`usize` results.

Contracts are admitted throughout the profile's function inventory, on
selected exports and on the internal functions they reach alike. A `requires`
or `ensures` expression meets the same closed type and callee rules as a
body. The aggregate emitter lowers a false `requires` to status 9 and a false
`ensures` to status 10 in the contract lane; the data wrapper publishes that
status through `__spx_data_status_v1` with a zero result carrier, exactly as
it publishes an arithmetic failure, and the module stays usable for the next
call. The generated facade maps statuses 9 and 10 to `SemapraxDataError`
with domain `semaprax.contract.v1`. The npm semantic recipe renders each
function's `requires` and `ensures` lines, naming the return value `result`,
so replay binds contracts byte for byte with the body. Functions that
declare effects are still rejected with `SPX-W121`.

A direct owned `Bytes` or `string` result can be observed through its ordinary
unprojected immutable views in `ensures`: for example,
`ensures byte_len(bytes_as_slice(result)) == 2usize`. Source verification binds
this exact return type only in the postcondition scope. Independent HIR scope,
view-type and loan replay authenticate the enclosing function's exact result
identity. This is the callee's provisional storage: it remains owned until all
postconditions and non-result cleanup complete. A failing postcondition drops
that storage and preserves the selected failure with no caller result write.
`result` remains absent from requires/body; contract transfers still refuse
`SPX-O105`, and this direct view rule admits no projected result fields or
escaping borrowed result. Cleanup and loan schemas and all physical byte bounds
remain unchanged. The `hir::provisional_result_borrow_tests::` regressions,
`cleanup_backends lexical_exits::provisional_result::` native O0/O2 probe, and
existing `owned_data lexical_exits::returned_owned_result_stays_protected_until_selected_postconditions`
interpreter/Core Wasm success, failure and reentry cases passed the
focused OPT-742 qualification. The native probe also confirmed that failed
postconditions leave the caller's result storage untouched.

The data-export module retains the historical void Core-Wasm signature for its
otherwise unused `spx_contract_fail` import. Data-export arithmetic, contract,
and byte-range failures publish through `__spx_data_status_v1`; they do not call
that fallback. The ordinary entry-wrapper profile separately uses the
status-carrying form. Keeping those profiles distinct preserves the frozen
legacy Project-v3 byte KAT without weakening typed status publication.

The classic, unmetered data profile retains its original pre-subtraction
stack check when **every** emitted body is a scalar leaf. The admitted
forms are literals, unprojected parameters, empty-statement blocks around
these expressions or a single `byte_len` on a slice parameter. No ordinary
calls, loops, owners, effects, contracts, function values or instances
qualify. Each actual frame must fit eight bytes. A mixed module uses the
general status-based stack check throughout.

The private stack starts at 131,072. Each wrapper reserves eight bytes and
the target charges at least one private depth unit before the only possible
host call, `spx_bytes_as_slice`. Reentry through any wrapper counts against
the same depth. A throwing import strands its depth charge with its frame.
An outer return can restore additional stack space. The first refused
activation cannot call out, so even 257 wrapper and target pairs need at
most 4,112 bytes of the 65,536 private bytes. The original check therefore
cannot fire. This argument assumes a conforming engine with sufficient
execution resources. It does not justify reuse after an arbitrary engine
interruption between reserving wrapper space and entering the target.

The ordinary Web wrapper reserves internal status values 11 and 12 for the
two byte-range outcomes, and 16 for the owned bounded byte buffer's element
bound, before dispatch through its existing failure import; they are not public
codes. Generated JavaScript maps them back to `semaprax.byte-range.v1` codes 1
(`start > end`) and 2 (`end > length`), and `semaprax.byte-buffer.v1` code 1
(`index_out_of_bounds`). Its exported `semanticStatus(error)` returns the same
frozen `semaprax.status.v1` triple used by scalar exports. This lane encoding
prevents those codes from colliding with arithmetic statuses without adding
ambient authority or changing the Core-Wasm import inventory.

The JavaScript facade accepts exactly an ordinary, attached, fixed-length
`Uint8Array`. It rejects `SharedArrayBuffer` backing, resizable backing,
detached buffers, other typed-array element types, `DataView`, and implicit
array-like coercion. It snapshots each argument before writing public scratch,
then packs non-overlapping ranges, checks their cumulative length, and invokes
Wasm synchronously. Mutation of the caller's array after the snapshot cannot
change the call. Separate parameter positions remain separate charged roots.
The wrapper authenticates the exact Wasm digest before instantiation and uses
the existing context-bound Project carrier verification; context-free carrier
inspection remains consistency-only.

## Diagnostics

The source-facing byte-data family is closed:

| Code | Meaning |
| --- | --- |
| `SPX-T260` | malformed, negative, or out-of-range `usize` literal |
| `SPX-T261` | fixed-array length or cumulative inline storage is outside the exact bounds |
| `SPX-T262` | fixed-array literal element/count disagrees with `[u8; N]` |
| `SPX-T263` | byte-data operation has the wrong arity, type, or ownership mode |
| `SPX-T264` | `Slice<u8>` escapes, is stored, or crosses a closed boundary |
| `SPX-T265` | an owner or array storage is moved, dropped, or replaced while lexically borrowed |
| `SPX-T266` | a byte view lacks an admitted source-level provenance origin or has an invalid range |
| `SPX-T267` | the allocation closure is cyclic, reaches a loop, exceeds 32 sites, or exceeds 2,097,152 bytes |
| `SPX-T268` | a new data type is used in an unsupported generic, variant, import, callback, async, or public ABI position |

Ordinary unknown-name, reserved-name, arity, move, and hostile-HIR failures
retain their established diagnostic when it is more specific. `SPX-T266` is
source-facing only for a malformed derivation; forged resolved HIR must fail
closed under the existing HIR-invariant diagnostic rather than being accepted
because a source diagnostic cannot be reproduced. Diagnostics are selected
before backend emission and are stable across targets and optimization levels.

## Legacy preservation

### Checked multiplication correction

The ordinary Core-Wasm emitter and aggregate/status emitter previously lowered
the unsigned multiplication overflow predicate with an eager integer `and`.
Although it included `right != 0`, the `UINT64_MAX / right` operand executed
first, so multiplication by a zero right operand trapped. This contradicted
the existing checked-u64 source contract, the interpreter's `checked_mul`, and
the native helper's short-circuit guard. Zero is a valid multiplier, including
when the other operand is `usize` maximum.

Both Wasm emitters now put the division-based overflow check inside a real
`if right != 0` block. Already evaluated operands are retained and multiplication
still executes afterward. This does not skip operand evaluation: a failure
while computing the left operand must still win even when the multiplier would
be zero. The aggregate emitter includes the new block in its failure-branch
depth, so genuine nonzero overflow still selects multiplication status 3 and
reaches the ordinary cleanup/status epilogue rather than continuing with a
wrapped product. The ordinary Core-Wasm lane retains its existing trap channel
for genuine overflow.

This is an explicit correctness exception to prior blanket artifact-byte
preservation statements: modules that emit `usize` multiplication intentionally
change Wasm bytes, including earlier Project profiles, and their derived npm
and target-evidence integrity bindings change accordingly. It is not a
profile-only workaround. Source meaning, admission, canonical source/HIR/Graph,
CleanupPlan, native code, descriptor schemas and public signatures are unchanged.
Modules that do not emit this operation are outside the correction. No existing
known-answer values are rewritten in this batch.

The authored regression gates cover both Wasm routes; zero on either side,
maximum and exact/overflowing products; nested failure branches; and the same
owned-result source through the interpreter, native O0/O2 and generated npm.
The owned fixture stages real Bytes before multiplication, observes success
consumption or failure cleanup, checks preserved failure output and same-instance
reuse, and checks earlier-addition failure before multiplication by zero.
Native provider failures retain their existing normalized semantic-failure
status; this does not claim a newly exposed native arithmetic-status ABI.
The owned-result cross-target fixture (`tests/owned_data/usize_mul.rs`) passed
locally on macOS arm64 with Rust 1.98, Apple Clang 21 and Node 24.3. This is
evidence for that fixture's interpreter/native O0/O2/npm cases, not execution
of every authored arithmetic regression or hosted validation. Formatting and
static review alone do not prove target execution or promote byte-data or
checked-arithmetic support.

The feature is additive and must be reachability-gated. When no new type or
operation is reachable:

- canonical source, HIR identities, Graph version/JSON/digest, CleanupPlan
  schema/bytes, native C11, Core-Wasm, Component, Web, npm, Rust SDK, status
  dictionary, and project-carrier bytes are unchanged;
- no byte runtime helper, import, memory, handle arena, wrapper branch, or
  type declaration is emitted;
- Project v1 and Project v2 manifest parsing, diagnostics, artifact inventory,
  and publication behavior remain frozen.

Project Manifest v3 may select `useful-data.v1`; earlier schemas must reject
that profile rather than silently reinterpret it. Disconnected stable-ID
export-root linking and the retained trusted Project binding are reused, not
reimplemented.

## Completion gates

Completion requires all of the following at one exact head:

1. Lexer/parser/canonical formatter round trips for `usize`, both array literal
   forms, all four types, and every operation, plus exact legacy byte KATs.
2. Source checker, iterative HIR resolver, recursive oracle, and hostile-HIR
   validator agreement for every diagnostic and ownership/provenance rule.
3. Graph v17, type-fact, Native64/Wasm32 layout, builder-budget, and legacy
   Graph v10-v16 preservation KATs.
4. Canonical cleanup builder/replay agreement for creation, move, borrowed
   read, call commit, branch, early failure, owned return, postcondition,
   reverse-order drop, and use-after-move rejection.
5. Exact capacity-minus-one, capacity, and capacity-plus-one tests for root,
   array, frame, allocation-site, and cumulative payload bounds.
6. `usize` zero/maximum arithmetic, overflow/underflow, unsigned ordering,
   division/remainder-by-zero, and checked physical-offset conversion tests.
7. Empty, one-byte, 65,536-byte external-root, 131,072-byte owned-buffer,
   embedded-NUL, `0xff`, invalid-UTF-8,
   aliased-view, nested-forwarding, index `len - 1`, index `len`, and
   `usize::MAX` execution cases.
8. Interpreter, native C11 O0/O2, and Node/Core-Wasm agreement for every
   success, `None`, arithmetic failure, branch, loop, move, and cleanup case.
9. Hostile native null/length and Wasm offset/length, overflow, public-scratch,
   fixed-memory, stale-handle, double-drop, and quota tests.
10. JavaScript/TypeScript tests for exact input types, detached/shared/
    resizable rejection, snapshot isolation, multiple arguments, cumulative
    charging, digest mismatch, offline pack/install, and compiler-free use.
11. A multi-module binary-frame validator/checksum Project that uses a magic
    fixed array, borrowed slices, total indexed reads, `usize`, existing
    `while`/mutation with an exact `Option<u8>` match per dynamic index, an
    owned copy/move/drop path, explicit stable-ID exports,
    and stable-ID display rename; it must execute equivalently through the
    interpreter, native O0/O2, Wasm, generated JS, and installed npm package.
12. Repository fmt, check, clippy with `-D warnings`, workspace tests,
    rustdoc, package verification, example checks, exact-head hosted Linux,
    macOS, Windows, and Rust 1.85 jobs, followed by an adversarial review with
    no unresolved P0/P1/P2 finding.

Local gates may justify only a local partial claim. Public completion and
completion-matrix promotion require the hosted jobs above at the same commit.

## Nonclaims

Portable Indexed Byte Data v1 does not claim general `Vec<T>`, arbitrary
element arrays or slices, const generics, mutable arrays/slices/bytes, append
or capacity management, unchecked indexing, slice-range syntax, UTF-8
decoding, byte-to-string conversion, owned-byte public return ABI, allocator
interoperability, aggregate/resource/generic data exports, imported byte
input or owned-byte output, files, stdin/stdout, WASI, callbacks, async,
threads, atomics, shared memory, memory growth, SIMD, components, registry
publication, signing, provenance, general aggregate matching in loops, or
general-purpose data processing.
