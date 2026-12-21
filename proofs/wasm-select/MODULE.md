# Selector results from complete Wasm files

The [earlier stack replay](STACK.md) proved returns from two function bodies.
It relied on Python to find those bodies. The [module replay](module_replay.py)
also places the entire emitted file in the Lean theorem. The new
[Lean decoder](Module.lean) determines which functions the export reaches.
Python still extracts slices for the earlier proof. To use that proof, Lean
must establish that decoding the whole file produces exactly those slices.

## Accepted module profile

The module must have the Wasm 1 header. The decoder reads lengths as
canonical unsigned LEB128 integers up to 32 bits and rejects truncation,
overflow, redundant high zero groups and trailing bytes. It checks each of
the following sections in order. Other sections are outside the profile.

| Section | Required contents |
| --- | --- |
| Types | Four function types for binary i64, unary i64, i32 failure and nullary i64 |
| Imports | Seven named `env` functions with exact kinds and signature indices |
| Functions | Helper 7 and wrapper 9 take two i64 values and return i64. Private main 8 has no arguments and returns i64. |
| Globals | One mutable i32 initialized to zero |
| Exports | Only the scalar export for `app.select`, bound to function 9 |
| Code | Three length-delimited bodies in declaration order with no leftover payload |

The wrapper and helper feed the existing decoded stack machine. The wrapper
must call index 7. The helper's only permitted import call is in the failure
guard. The proof excludes that path for the admitted wrapper. There is no
start section, indirect call or reachable call to the private main.

## Private entry

The v2 profile also checks function 8 independently. The [graph
check](private_entry.py) requires a nullary `app.main` whose only expression
calls `app.select` with two i64 literals between 0 and 63. This interval
fits one nonnegative signed LEB128 byte. The decoder in Lean checks the
private function's local declaration, guard, both immediate constants,
direct call to function 7, temporary at local 0, depth restoration and
end marker. The proof checks the decoded arguments against the graph
even when changing one would leave the computed answer unchanged.

The `privateEntry` theorem starts at the private entry with depth zero.
Its call enters the helper with depth one and a separate temporary.
Lean evaluates the decoded helper program and returns the checked graph
answer with depth restored to zero. A [Node probe](observe_entry.mjs)
adds temporary exports for function 8 and global 0 to test copies.
It preserves the code section and checks the original and a changed call.
At starting depths 0 and 254 both calls restore their starting depth.
At 255 the helper hits the guard. At 256 the caller hits it first.
Node checks failure code 18 and depth 257. Lean models a taken guard as
a refused result and checks both starting depths on the original.

All five recorded sources call `select(4, 9)`. Changing the first
argument to 12 leaves valid Wasm with a different result in every case.
Lean checks each changed result against the Node observation and the
graph evaluator at the changed arguments. The source binding separately
rejects each altered call.

## Evidence and controls

For each of the five exports the generated `returns` theorem starts at
`SelectorModule.run file x y depth`. For all 64-bit arguments and all
initial 32-bit depths it yields the checked graph result and restores
depth to zero. At a concrete solver witness Lean also executes the entire
module after a comparison inversion. The two results must be distinct and
must agree with the recorded Node observations.

Sixteen controls per export exercise the version, section order,
type signature, import name and signature, helper signature, global
mutability, export name and index, code size and body count, helper and
wrapper lengths, a noncanonical section length, truncation and a trailing
section. Ten more change the entry size, local type, guard comparison
and status, constant type, call target, local store, decrement, local
load and end marker. Both Python and Lean must refuse extraction even
for edits that preserve Wasm validity. The receipt includes the digest
for each control. The decoder also checks the u32
boundary, excessive continuations and truncated vectors in isolation.

## Reproduce

Use the trusted tool paths and private scratch directory from the
[original replay](README.md). Run each command separately.

```sh
"$PY" -I -B proofs/wasm-select/test_private_entry.py
"$PY" -I -B proofs/wasm-select/module_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" > "$SCRATCH/module.json"
"$PY" -I -B proofs/wasm-select/module_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" --verify "$SCRATCH/module.json"
```

The [recorded run](module.json) uses `semaprax.wasm-selector-module.v2`
and binds the fresh artifacts, controls,
proof source, tool hashes and axiom inventory. Four files were 301 bytes
and one was 312 bytes. Each of the five module theorems lists only
`propext`, `Classical.choice` and `Quot.sound`. The higher Lean recursion
and heartbeat limits apply only inside the generated namespaces for
the complete file literals. They allow kernel reduction to traverse the
byte lists. The default corpus must match
the source, graph, reified AST and module digests in [stack.json](stack.json).
An explicit `--source` selects a different canonical input for the same
admission and theorem checks. The changed first argument flips bit 3.
For custom inputs it may produce the original answer. Exact receipt verification requires identical
inputs and tools.

Python remains responsible for recording file bytes faithfully, hashing
artifacts and translating the graph into Lean. The modeled instruction and
ABI semantics, Lean and its reported axioms, runtime engine and host remain
trusted. These checks cover one constrained export profile. They supply
neither general Wasm validation nor a theorem about the production compiler
on arbitrary programs.
