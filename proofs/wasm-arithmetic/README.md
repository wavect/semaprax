# Checked arithmetic from Kernel-0 to Core Wasm

The validator checks one public export, `app.select`. Its arguments can
be any two signed 64-bit values. The name comes from the
[selector ABI](../wasm-select/Module.lean). This profile replaces the
conditional with an arithmetic expression.

## Reproduce the checks

Use absolute paths to a trusted SEMAPRAX CLI, Lean 4.34.0, Node with
WebAssembly and Web Crypto, Python 3.11 or newer and an existing private
scratch directory. Run from the repository root. The local receipt binds
the tool executables by filename and SHA-256, including the Python
interpreter. Rebuilding the compiler can legitimately change the receipt.

```sh
export SPX LEAN NODE
"$PY" -I -B proofs/wasm-arithmetic/test_runtime.py -v
"$PY" -I -B proofs/wasm-arithmetic/test_replay.py -v
"$PY" -I -B proofs/wasm-arithmetic/replay.py \
  --compiler "$SPX" --lean "$LEAN" --node "$NODE" --scratch "$SCRATCH" \
  --verify proofs/wasm-arithmetic/receipt.json
```

Omit `--verify` for a fresh local receipt on stdout. Supply
`--source /absolute/path/source.spx` to validate a single canonical module
instead of the corpus. Add `--artifact /absolute/path/app.wasm` to require
byte equality with an existing artifact. The validator always recompiles.
An extra newline, a changed module or a stale receipt fails admission.
A single custom expression can reach fewer fault codes than the corpus.

```spx
module select;

@id("app.select")
fn select(x: i64, y: i64) -> i64
{
    (x + y) * (x - y) / -y % x
}

@id("app.main")
fn main() -> i64
{
    select(4, 9)
}
```

Use exactly these declarations and a final LF. The two private entry
arguments may be integers from 0 through 63. The exported expression
may use `x`, `y`, negation, `+`, `-`, `*`, `/` and `%`. The renderer
preserves the operator tree with canonical parentheses. Replay accepts
at most 16 KiB of source, 128 expression nodes and 32 levels including
the root. The module decoder and Lean resource bounds also apply.

## What Lean checks

1. [Host](Host.lean) models the checked imports with signed magnitudes
   and compares them with [Kernel-0](../kernel0-lean/Kernel0.lean).
   The `semaprax.arithmetic.v1` codes are 1–3 for addition, subtraction
   and multiplication overflow, 4–5 for division by zero and overflow,
   6–7 for the corresponding remainder faults and 8 for negation overflow.
2. [Source](Source.lean) substitutes the two input values into the
   expression. It gives a Kernel-0 reduction sequence to the returned
   integer or a fault in its evaluation context. `FaultAt` refines
   `FaultRedex` with the first failing operation and code.
3. [Machine](Machine.lean) proves stack execution for any continuation
   and initial stack. A failed import stops execution before the next
   instruction. The byte interpreter decodes local indices and call
   slots independently of the tree encoder.
4. [Module](Module.lean) checks exact source rendering and the complete
   module, including the typed import order, private entry, wrapper and
   helper. For every admitted pair and incoming 32-bit depth, the wrapper
   resets depth. A normal return leaves zero. A throwing import skips
   the epilogue and leaves one. The theorem concerns the exported call.
   It does not assert execution of the private entry.

[Replay](replay.py) invokes `fmt --check`, `graph` and `build --target
wasm --certify --export app.select`. With `--certify` every `i64` operation is a
call of its host import. The proof covers that module only. A plain build
computes the same operations inline and calls an import only for a failure;
nothing here covers its bytes. Replay reifies a candidate tree, then instantiates
the theorem with literal source and artifact bytes using `by decide`.
It checks the exact theorem inventory and permits only `propext`,
`Classical.choice` and `Quot.sound`. Controls change source, a local
index, an import name, import order and both depth adjustments. Where
applicable they also replace a binary operation and swap the operands.

## What runs outside Lean

[Python](runtime.py) reconstructs the scalar runtime from a pinned
browser template and the fresh module digest. [Node](observe.mjs) loads
the exact emitted JavaScript and module twice. It leaves one instance
untouched and instruments the arithmetic imports when linking the other.
Both must produce the same value or branded failure. A separate Python
oracle checks each input, ordered call, operand, result and status.
The grid has eleven values per argument. When the grid contains both
outcomes, 257 identical failures precede a final success on each instance.

The [receipt](receipt.json) counts input pairs once across the two
instances. A recovery is a success immediately after a failure.
These observations do not expose the private depth global. The proof
assumes the modeled Wasm instructions, non-reentrant host imports,
exception propagation and ABI. The JavaScript engine, compiler, parser
and graph builder have no general correctness theorem here. The proof
does not cover memory, ownership, cleanup or other targets.
