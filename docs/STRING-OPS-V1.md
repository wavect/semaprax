# String Operations v1

Audience: language users, tool authors, and compiler contributors.

Status: implemented in this tranche. Three prelude-style intrinsic functions
admitted wherever owned `string` values are already admitted.

## Operations

| Source name       | Reserved stable identity   | Signature                     | Argument ownership |
| ----------------- | -------------------------- | ----------------------------- | ------------------ |
| `string_len`      | `core.string.len`          | `(s: string) -> i64`          | borrowed read      |
| `string_concat`   | `core.string.concat`       | `(a: string, b: string) -> string` | both consumed by move |
| `string_is_empty` | `core.string.is_empty`     | `(s: string) -> bool`         | borrowed read      |

Length is the UTF-8 byte length on every backend; `string_is_empty(s)` is
exactly `string_len(s) == 0`.

## Admission shape

Compiler-reserved free functions avoid two larger changes:

- **Method-call syntax** (`s.len()`) would require primitive-receiver dispatch
  in the verifier, resolver, validator, cleanup planner, graph projection, and
  both backends. Method calls currently require class receivers only.
- **Prelude declarations** (like the compiler-owned `Option`/`Result`
  variants) would change every program's revision digest because the Graph
  binds the whole prelude contract unconditionally, breaking pinned digests
  for programs that never use strings.

Instead, a call to one of the three reserved names resolves to an ordinary
monomorphic [`hir::ResolvedExprKind::Call`] whose callee carries the reserved
`core.string.*` identity. Consequences:

- Parser, canonical formatter, and graph JSON need no new syntax or node
  kinds; intrinsic calls project as ordinary `"call"` nodes bound to their
  reserved identity, so projections stay deterministic and programs that
  never name the operations keep byte-identical output (verified against the
  base revision: identical revision digest and identical Graph JSON bytes).
- No new diagnostic codes were needed. Intrinsic calls verify through the
  ordinary monomorphic call machinery with synthetic signatures, so they reuse
  the established families exactly: `SPX-T204` (arity), `SPX-T205`
  (argument type), `SPX-T225` (type arguments), `SPX-S113` (reserved name),
  `SPX-H006` (HIR invariant failures including resolved use-after-move).
- The names are compiler-reserved: declaring a function named `string_len`,
  `string_concat`, or `string_is_empty` is rejected with `SPX-S113`, mirroring
  how prelude type names are protected.

## Ownership

Consumption follows existing String move-checking:

- `string_concat` arguments use the same synthetic `own` parameter shape as an
  ordinary declared `string` parameter, so the shared transfer machinery marks
  them moved. A later use of a consumed argument is a compile-time diagnostic
  (`resolved value ... used after it was moved`, `SPX-H006`), never a backend
  accident.
- `string_len` / `string_is_empty` use non-transferring parameters, so reads
  leave the operand available.

The additive [Named String Length Conditions v1](STRING-LENGTH-CONDITIONS-V1.md)
reads a whole named owner directly when `string_len` occurs in a `while`
condition. Other String place reads retain their existing clone behavior.

## Backends

- Native C11: helpers append only when used, preserving prior projection bytes.
  Consuming operations free inputs at the operation site, like owned equality.
- Wasm32: optional `spx_string_len`/`spx_string_concat` imports append only
  when used; `is_empty` is `len` + `i64.eqz`, preserving unused-module bytes.
- Interpreter: intrinsic calls evaluate inside the scalar profile with the
  same byte semantics; user functions taking strings remain outside the
  profile exactly as before.

The separately selected [Internal String Interpreter v1](INTERPRETER-INTERNAL-STRINGS-V1.md)
adds implemented internal String-call regression evidence behind unchanged external
scalar/borrowed inputs and scalar results. Its distinct command/report does
not widen ordinary `interpret` or any Project execution profile.

## Evidence

The later [native inline String settlement correction](NATIVE-INLINE-STRING-SETTLEMENT-V1.md)
adds hosted-green release failure-path allocation evidence for ordinary C11 and
stdout-transcript execution. It intentionally changes String-bearing native
function bodies while preserving intrinsic signatures and diagnostics. It
is complemented by the authored [native String contents correction](NATIVE-STRING-CONTENTS-V1.md),
which preserves embedded NUL through all ordinary/native stdout operations.
Both native corrections have hosted-green release evidence. Ordinary Wasm
String drop remains a distinct profile requirement; the value fixtures below
are not themselves physical settlement evidence.

The explicit [Standalone Wasm Internal String Settlement v1](WASM-INTERNAL-STRINGS-V1.md)
adds hosted-green release compiler/host ownership evidence without changing
ordinary Wasm imports or package admission. Its bounded capacity outcomes
and absorbing unexpected-failure state are separate from language failures.

`tests/language/string_ops_v1.rs` proves canonical round-trip, deterministic graph JSON
with pinned fragments, HIR binding to the reserved identities, stable
diagnostics (type error, arity, shadowing, use-after-move), borrowed-read
non-movement, interpreter agreement, native C11 O0/O2 execution equality, Node
Wasm execution equality, and the byte-gating of helpers/imports for programs
that do not use the operations. `examples/string_ops.spx` is the canonical
committed example exercised by the examples suite.

---

## String operations breadth v2 (2026-08-24)

Status: implemented in the `feat/string-ops-breadth-v2` tranche. Four more
prelude-style intrinsics extend the same admission shape; everything above is
unchanged.

### Operations

| Source name           | Reserved stable identity         | Signature                              | Argument ownership        |
| --------------------- | -------------------------------- | -------------------------------------- | ------------------------- |
| `string_starts_with`  | `core.string.starts_with`        | `(s: string, prefix: string) -> bool`  | both borrowed reads       |
| `string_contains`     | `core.string.contains`           | `(s: string, needle: string) -> bool`  | both borrowed reads       |
| `string_len_chars`    | `core.string.len_chars`          | `(s: string) -> i64`                   | borrowed read             |
| `string_from_char`    | `core.string.from_char`          | `(c: char) -> string`                  | copied scalar, no transfer|

`string_len_chars` counts Unicode scalar values, so `"héllo"` has a char
length of 5 while its UTF-8 byte length (`string_len`) is 6 on every backend.
An empty needle/prefix follows the ordinary substring convention: every string
starts with and contains the empty string.

### Counting scalars in native text

Length-delimited owners and borrowed views share a
[byte counter](../src/codegen/native_emit/text_count.c). On validated
UTF-8, every byte except a continuation byte starts a scalar. An embedded
NUL counts once. A combining mark counts separately from the preceding
letter. Input validation still happens at the ordinary boundary.

Each complete group of eight bytes is loaded with `memcpy`, which also
works at an unaligned address. The two high bits in each byte identify
a continuation. The resulting eight byte lanes hold either zero or one.
Multiplication by a word of eight ones in base 256 places their sum in
the high byte. No lane sum can exceed eight. The sum is independent of
byte order. A byte loop handles the last zero to seven bytes without
reading past the span. Subtracting the continuation count from the byte
length gives the result. No allocation, alignment or terminator is
required. The older NUL-terminated profile retains its own loop.

The [probe](../benchmarks/bend2-law-v1/scalar_count_probe.c) exercises
all eight alignments and exact-size buffers. See the [matched native
measurement](BEND2-REVIEW.md#counting-unicode-scalars) for one workload.

### Why `string_char_at` did not land

A character-indexing operation (`string_char_at(s, index) -> char`) was part
of the planned wave but is not admitted. Its negative/out-of-bounds story has
no home: the compiler's normalized runtime failure lattice carries exactly two
classes today (`semaprax.contract.v1`, `semaprax.arithmetic.v1`; see the
OpenAPI status schema and the native status runtime), with no range/bounds
class, and inventing one would require editing the shared failure machinery
far beyond the additive intrinsic-table seams this wave committed to. The
contingency named in the plan applies: `Option<char>` is not an alternative
because `char` payloads are not admitted inside `Option`. `string_len_chars`
lands instead as the third borrowed read, and indexing stays out of scope
along with slicing and mutation.

### Admission and gating

Same architecture as v1: reserved names resolve through the synthetic
signatures into ordinary monomorphic calls bound to their `core.string.*`
identities; parser, canonical formatter, resolver/HIR, verifier, semantic
graph, cleanup planning/replay, interpreter, and both backends consume the
extended table without new node kinds or diagnostic codes. The only table
extension beyond name/id/arity bookkeeping is per-parameter expected types:
`resolved_params`, `ast_params`, and the two HIR argument checks now consult
`StringOp::param_types()` so `string_from_char` admits exactly one `char`.

Backends gate breadth-v2 lowering as one separate group:

- Native C11 appends `NATIVE_STRING_OPS_V2_RUNTIME_C` (helpers
  `spx_string_starts_with`, `spx_string_contains`, `spx_string_len_chars`,
  `spx_string_from_char`) only when a program reaches a v2 call. Borrowed
  operations free their staged input buffers at the operation site exactly
  like the first-wave reads; `string_from_char` allocates one fresh owned
  buffer from the scalar's UTF-8 encoding and consumes nothing. An immediate
  [append](NATIVE-STRING-CONTENTS-V1.md#appending-in-place) or
  [format field](CHECKED-LITERAL-FORMAT-V1.md) can use the encoded bytes
  directly in profiles that allow those optimizations.
- Wasm32 emits four host imports as one group directly after any first-wave
  imports (deterministic gap-free indexes computed from which groups are
  present). First-wave-only programs keep byte-identical modules, and
  programs without any operations keep byte-identical output on both
  backends.
- Interpreter evaluates all four inside the scalar profile with identical
  semantics (`chars().count()` for scalar counting).

### Evidence

`tests/language/string_ops_v2.rs` proves canonical round-trip, deterministic graph JSON
with pinned fragments for the four new identities (and their absence for
first-wave-only and operation-free programs), HIR binding with ownership
modes, stable diagnostics (argument type including the `char` parameter,
arity for one- and two-argument forms, reserved-name shadowing,
use-after-move behind a borrowed read), borrow non-movement, interpreter
agreement, native C11 O0/O2 execution equality over ASCII, empty strings,
whole-value prefixes, and 1–4-byte scalar content, Node/Wasm execution
equality, and the group-gating byte guarantees. `examples/string_ops_v2.spx`
is the canonical committed example exercised by the examples suite.

---

## Canonical numeric text v1 (2026-09-05)

Status: locally evidenced additive implementation.

Two compiler-owned conversions remove the need for handwritten digit tables:

| Source name | Reserved stable identity | Signature | Result |
| --- | --- | --- | --- |
| `string_from_i64` | `core.string.from_i64` | `(value: i64) -> string` | canonical base-10 signed text |
| `string_from_usize` | `core.string.from_usize` | `(value: usize) -> string` | canonical base-10 unsigned text |

There are no leading zeroes. Zero is `"0"`; negative `i64` values carry one
leading ASCII `-`; every `i64` and every semantic 64-bit `usize` value is
representable. Both parameters are copied scalars and each result is one fresh
owned UTF-8 string. The operations are infallible within the existing bounded
runtime allocation contract and introduce no effect or ambient authority.

They use the same reserved-call admission, diagnostics, deterministic graph
projection, and cleanup rules as the earlier operations. Native C11 adds two
reachability-gated helpers, and Core Wasm adds a separate two-import group after
the earlier string-operation groups. Programs that do not use numeric text,
including every earlier v1/v2 string fixture, keep their generated bytes.
The reference interpreter renders the same decimal spelling directly.

`tests/language/string_numeric_text.rs` covers canonical round-trip, graph and
HIR identities, exact type and reserved-name diagnostics, interpreter results,
native execution, Wasm validation and Node execution, maximum `usize`, negative
`i64`, and helper/import gating. This is focused local evidence; it does not
promote the broader cross-backend or standard-library completion rows.

## A host without memory

A native program ends with `semaprax.allocation.v1` code 1 when the host has no
memory for a `string`, a `Bytes`, a map or a set (#2993). Before, the process
aborted. The status is reported like any other, so an executable without
`permit` exits with 73, and every live owner is released first.

- It is a **host status**. It says nothing about the program.
- The **default Web package** gives the same status when the JavaScript engine
  has no memory for the storage of a value (#3037). The module releases every live
  owner of the call in the order of its cleanup plan, so the next call on the same
  instance works as before. Memory that the module cannot grow is no failure: the
  loader holds the value instead. As in a native program, a failed allocation inside
  `string_format`, a vector operation or `stdin_read` gives the status of that
  operation. A module with these checks has the custom section
  `semaprax.host-memory.v1`; its loader refuses a module without it by that name.
- The **interpreter** gives the same status when it has no memory for a `string`
  or for one more entry of a map or set. The same applies to the temporary
  zero-filled buffer in `bytes_zeroed` and `bytes_zeroed_bounded`. The final
  shared allocation for `Bytes` (including `bytes_copy`) and the interpreter's
  own small structures can still end the process on allocation failure.
- It covers literals, copies of a `string`, `string_concat`, `+=`,
  `string_from_char`, `string_from_i64`, `string_from_usize`, `string_from_str`,
  `string_from_utf8`, `string_trim`, `string_slice` and `file_read_text`.
- It covers `bytes_copy`, `bytes_zeroed` and `bytes_zeroed_bounded`, and the
  storage of maps and sets with every copy that they make. An operation of a
  map leaves the map as it was.
- Operations with an own status for missing memory keep it: `string_format`
  (`semaprax.string-format.v1` code 1), vectors (`semaprax.vec.v1` code 3),
  `Box` (`semaprax.box.v1` code 1), lists, and host input such as files.
- Native `str_contains` does not allocate a heap search table. The
  [resource-output profile](PROJECT-MANIFEST-V28.md#resource-output)
  uses constant scratch space even for a large needle.
- Native Project commands in the stdin-stream text and data profiles report
  the allocation status when the emitter can release every live owner. A
  constructor with no cleanup order for that exit still aborts. The two
  older stdin-stream profiles with terminated strings, library providers and
  older Project command profiles retain their original allocation policy.

An operation that can also fail in the language, such as `map_add` or
`bytes_zeroed_bounded`, takes its own planned exit. The other points of one
function share one exit, `spx_text_memory`, which releases each owner whose live
flag is set. No cleanup plan names it. A refused `bytes_copy` or single write
leaves through the same releases. `tests/useful_data/text_memory.rs` fails each allocation of a run once.

The plan has no exit for these points, so it states no order for them. The order
is still that of the plan builder. Native C and Wasm run it again
(`src/cleanup_plan/unplanned_release.rs`): it must rebuild the plan of the
function exactly, and at each such point it notes its live owners in the order
that an exit there would have. If one order holds all those notes and every
finalizer vector of the plan, the function has the shared exit. A join sorts live
variants, and an assignment gives an owner away and takes it back, so there can be
no such order. Each refusal then releases what the builder noted for it. A point
without a note is refused at compile time. The interpreter unwinds
such a failure without cleanup actions, so it shows no order. A join over the
length limit can fail in the language; it takes its own planned exit.

## Proposed checked allocation successor

[Checked String Allocation v1](CHECKED-STRING-ALLOCATION-V1.md) specifies an
explicit successor profile and a private native allocator-kernel precursor.
Its direct-constructor physical-failure gate is authored but unexecuted;
production source/HIR/cleanup/emitter and interpreter/Wasm integration remain
pending. #724's complete typed codec failure obligation is not satisfied by that
precursor. Existing profiles retain their
current bytes and allocation policy.

The additive [Owned String Transfer v1](OWNED-STRING-TRANSFER-V1.md) defines
explicit named-owner `string_take` separately. Its source implementation and
owning gates await qualification; it preserves this document's default clone
behavior and does not imply general projected moves or public ABI promotion.
