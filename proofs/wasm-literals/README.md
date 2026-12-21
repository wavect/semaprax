# Raw Core Wasm string literals

The [ordinary raw emitter](../../src/wasm.rs) can supply an embedding
host with a module that calls `spx_string_new(ptr, len)`. The host sees
byte ranges in the exported memory. This path is separate from the
[standalone String profile](../../docs/WASM-INTERNAL-STRINGS-V1.md).
Legacy Web publication still refuses owned Strings.

## Two ways a valid module can fail

An active data segment must fit before the host can grow memory. The old
raw emitter requested one page even when it wrote more than 64,512 bytes
after the 1,024-byte prefix. With a 64,513-byte literal, Node accepted
the module and then rejected instantiation (#2800).

The [scalar emitter](../../src/wasm/scalar_emit.rs) used unsigned LEB128
for a pointer carried by `i32.const`. At 8,192 the bytes `80 40`
decode as −8,192. The signed encoding `80 c0 00` gives the intended
address. Both pointer and length now use signed i32 immediates. They
carry memory32 bit patterns, so hosts should interpret them as unsigned
byte offsets and lengths (#2801).

## Bounds and preservation

Let `n` be the sum of the **distinct** literal lengths in UTF-8 bytes.
The initial page count is `ceil((1024 + n) / 65536)`. The table checks
the exclusive end before appending each new value. The conservative
limit `1024 + n < 2^32` keeps even a trailing empty literal's address
representable. An unrepresentable end produces `SPX-W116`. A duplicate
reuses its earlier address without adding bytes.

[Lean](Literals.lean) models arbitrary byte strings after UTF-8 encoding.
It proves minimum page count and capacity, preservation of earlier
addresses and contents across insertions, and exact reads from an
initialized memory for every literal in any successfully collected
sequence (#2802). The proof assumes a zeroed memory and one active
segment at 1,024. It does not formalize the Rust traversal, binary
encoder, engine, host ownership or behavior after memory mutation.

## Focused reproduction

From the repository root with Lean 4.34.0 and Node installed, run each
check separately.

```sh
lean -j1 proofs/wasm-literals/Literals.lean
cargo test --locked -j1 -p semaprax --test wasm -- scalar_local_layout::raw_string --test-threads=1
cargo test --locked -j1 -p semaprax --lib -- raw_literal_table_refuses_unrepresentable_ends_before_allocation --test-threads=1
```

The [integration cases](../../tests/wasm/scalar_local_layout.rs)
check canonical round trips, graph identity, raw and resolved emission,
Wasm validation, the exact memory and data sections, and live Node
callbacks. The test host compares each pointer, byte count and literal
with the expected values before returning an opaque handle. It covers
empty and repeated literals, UTF-8 at a page crossing, a three-page
table and second-literal offsets 8,191 through 8,193. The
[overflow test](../../src/wasm.rs) exercises the largest admitted
exclusive end and both addition failures without allocating gigabytes.

## Local results on 2026-12-21

The raw module containing 64,512 ASCII bytes was byte-identical before
and after the fix. At 64,513 and 65,536 bytes, Node rejected both old
modules during instantiation and loaded both new modules with two pages.
The six filtered Wasm harness tests and two existing fixed-memory text
tests passed, including refusal of an unreachable owned String.
The overflow test ran in isolation with the exact table definition and
the rebuilt library's diagnostic type. A separate encoder check included
the memory32 sign bit and maximum address without allocating those ranges.

Lean reported only standard axioms for eight named results. The
rebuilt CLI regenerated all 15 [arithmetic cases](../wasm-arithmetic/receipt.json)
with identical source, graph, module and runtime records and the same
Lean proof input digest. The earlier receipt retains its original compiler
pin. The full quality gate was outside this focused check.
