# One source and two linked results

[joint_replay.py](joint_replay.py) checks five selector functions on a
Darwin arm64 host. For each program it places the exact canonical source
bytes, the function's linked arm64 words, the complete Wasm file and one
reified graph in the same Lean proof. The result is a family of statements
indexed by **all pairs of 64-bit inputs and every incoming i32 depth**.

## What the proof says

For each signed pair `x, y`, the modeled arm64 return register and the
modeled Wasm export both yield the value of the same graph expression.
The Wasm export resets depth to zero. The private Wasm call takes the
literal pair `4, 9` from the source and has the outcome given by the
[frame model](../wasm-select/MODULE.md#private-entry). No private arm64
failure behavior is inferred from this last fact.

1. The [native replay](replay.py) checks and emits each source, links
   the private probe at `-O2`, extracts its instructions and compares
   executions on 64 input pairs against the graph. The native [Lean
   proof](GRAPH-PROOF.md) decodes and proves the linked word list.
2. The CLI must agree with the emitter on the graph. A new CLI build
   produces the complete Wasm file. Digests of the source, graph, reified
   expression and Wasm file must agree with the [module corpus](../wasm-select/module.json).
   Prior proof outcomes carry no weight in the joint theorem.
3. [Source.lean](../wasm-select/Source.lean) checks the source bytes
   and the whole module against that same expression. The joint theorem
   combines its result with the linked instruction proof.
4. Removing the native return, substituting the next program's Wasm file
   and appending a newline to the source must each invalidate the
   corresponding check. Unexpected theorem dependencies fail replay.

## Reproduce

Use the absolute tool paths, Python environment and `select-emit` helper
from the [native replay](README.md) with the SEMAPRAX CLI in `SPX`.
Run each command separately from the repository root.

```sh
D=proofs/darwin-select
set -- --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" --clang "$CLANG" --scratch "$SCRATCH"
"$PY" -I -B "$D/test_joint_replay.py"
"$PY" -I -B "$D/joint_replay.py" "$@" > "$SCRATCH/joint.json"
"$PY" -I -B "$D/joint_replay.py" "$@" --verify "$SCRATCH/joint.json"
```

The [receipt](joint.json) includes the instruction lists, artifact hashes,
tool identities, generated proof digest and axiom inventory. Identical
replay requires the same inputs and reproducible linked images. The arm64
proof depends on the audited native `bv_decide` obligations recorded in
the inventory in addition to the ordinary Lean axioms.

The theorem relates values under the two instruction models. It trusts
the literal file transfer, Mach-O extraction, ABI, model semantics, Lean
and the listed axioms. The source projection has a fixed module and two
declarations. The wrapper receives a fresh native context. General memory,
side effects, cleanup, other functions, other targets and behavior outside
these models are outside this result.
