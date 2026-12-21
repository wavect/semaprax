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
start section, indirect call or reachable call to the private main. The
decoder checks the latter's body framing and final end marker. Node validates
the whole module, including the private function's instruction types.

## Evidence and controls

For each of the five exports the generated `returns` theorem starts at
`SelectorModule.run file x y depth`. For all 64-bit arguments and all
initial 32-bit depths it yields the checked graph result and restores
depth to zero. At a concrete solver witness Lean also executes the entire
module after a comparison inversion. The two results must be distinct and
must agree with the recorded Node observations.

Sixteen malformed files per export exercise the version, section order,
type signature, import name and signature, helper signature, global
mutability, export name and index, code size and body count, helper and
wrapper lengths, a noncanonical section length, truncation and a trailing
section. Both Python and Lean must refuse extraction. The receipt includes
the digest for each malformed file. The decoder also checks the u32
boundary, excessive continuations and truncated vectors in isolation.

## Reproduce

Use the trusted tool paths and private scratch directory from the
[original replay](README.md). Run each command separately.

```sh
"$PY" -I -B proofs/wasm-select/module_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" > "$SCRATCH/module.json"
"$PY" -I -B proofs/wasm-select/module_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" --verify "$SCRATCH/module.json"
```

The [recorded run](module.json) binds the fresh artifacts, controls,
proof source, tool hashes and axiom inventory. Four files were 301 bytes
and one was 312 bytes. Each of the five module theorems lists only
`propext`, `Classical.choice` and `Quot.sound`. The higher Lean recursion
and heartbeat limits apply only inside the generated namespaces for
the complete file literals. They allow kernel reduction to traverse the
byte lists. The default corpus must match
the source, graph, reified AST and module digests in [stack.json](stack.json).
An explicit `--source` selects a different canonical input for the same
admission and theorem checks. Exact receipt verification requires identical
inputs and tools.

Python remains responsible for recording file bytes faithfully, hashing
artifacts and translating the graph into Lean. The modeled instruction and
ABI semantics, Lean and its reported axioms, runtime engine and host remain
trusted. These checks cover one constrained export profile. They supply
neither general Wasm validation nor a theorem about the production compiler
on arbitrary programs.
