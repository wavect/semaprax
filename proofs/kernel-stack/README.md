# Kernel-0 lowering and complete Wasm files

The general result covers every **finite evaluation derivation** of the
[Kernel-0 syntax](../../docs/SEMANTIC-KERNEL-V1.md). It quantifies over
the function table, binding environment, expression and initial operand
stack. A separate validator checks concrete source and module bytes
against that same model. [`Bridge.Certified`](core/Certified.lean)
requires [symbolic agreement](Agreement.lean), [independent execution](core/Joint.lean)
and a [structural proof](core/SIMULATION.md) for all functions and branch arms.

## What is proved

1. [Eval](Eval.lean) evaluates integers, booleans, variables, all checked
   arithmetic and comparisons, unary operators, lazy connectives, conditionals,
   lets and calls. The argument rules preserve order and stop on the first
   fault. The model uses the [arithmetic ABI](../wasm-arithmetic/Host.lean).
2. [Bindings](Bindings.lean) proves simultaneous closing commutes with
   contracting the innermost binder. [Source](Source.lean) constructs
   `Kernel0.Steps` from a closed expression to its value or a
   `Kernel0.FaultRedex`. The existing small-step relation has no numeric
   status. The refined evaluation carries the arithmetic code.
3. [Lower](Lower.lean) compiles the table and proves simulation.
   A successful evaluation pushes one value above the original operand
   stack. A call consumes arguments in reverse stack order and enters
   the callee with the ordinary parameter order and an empty operand
   stack. A failure propagates through the unexecuted suffix.
4. [Execute](Execute.lean) runs symbolic instructions independently of
   the evaluation derivation. Every finite run gives the same answer for
   all sufficiently large nesting budgets. This implies uniqueness of
   both stack and environment evaluation results. [Check](Check.lean)
   returns a derivation with each source result, including failures.
   Exhaustion or a missing premise yields no certificate.
5. [Encoding](Encoding.lean) assigns typed local slots, checks the
   operand types of both branches, selects arithmetic imports and
   comparison opcodes and encodes signed and unsigned immediates.
   [Module](Module.lean) constructs the type table in first-use order,
   all imports, functions, global, export, local declarations, instruction
   bodies, depth guards and entry wrapper. [Render](Render.lean)
   independently prints the canonical source from the same function
   table and validated names.
6. [Scalar Wasm execution](core/README.md) starts from the raw module
   and checks the final depth and every import event. The source,
   symbolic stack, decoded machine and Node must agree on the return
   value or exact arithmetic fault.
7. [Decoded instruction simulation](core/SIMULATION.md) applies to any
   function table satisfying the structural relation. It follows
   source evaluation through calls, including a possible refusal at
   depth 257. Concrete certificates rule out that refusal. For checked
   call graphs whose longest path fits the runtime budget, the
   [ranked proof](core/Ranked.lean) does so without a measured run.
8. [Executable lowering](core/Build.lean) checks source admission and
   generates an instruction image. [Totality](core/Total.lean) derives
   a finite source evaluation, source steps and an eventual matching
   export for every accepted program with a checked rank budget.
   The file theorem adds one premise, equality of the independent
   decode with the generated image. Both hold for a plain and for a
   certified build.
9. [Complete file serialization](codec/README.md) discharges that
   decoder equality for every successful invocation of the Lean
   writer. A [single-input verifier](codec/README.md#verify-another-file)
   also compares the bytes with the Rust build and can return them
   after the source, runtime and constructive checks pass.
10. [Resource bounds](total/README.md) derive writer success from
    admission and numeric conditions, with no supplied encoding or
    static-validation premise.

## Run one check at a time

Use absolute paths to a trusted SEMAPRAX CLI, Node with WebAssembly and Web
Crypto, Lean 4.34.0, Python 3.11 or newer and an existing private scratch
directory. Run from the repository root.

```sh
export SPX NODE LEAN
"$PY" -I -B proofs/kernel-stack/test_reify.py -v
"$PY" -I -B proofs/kernel-stack/test_artifacts.py -v
"$PY" -I -B proofs/kernel-stack/test_replay.py -v
PATH="$(dirname "$NODE"):$PATH" "$PY" -I -B proofs/kernel-stack/core/test_trace.py -v
"$PY" -I -B proofs/kernel-stack/replay.py \
  --compiler "$SPX" --lean "$LEAN" --node "$NODE" --scratch "$SCRATCH" \
  --verify proofs/kernel-stack/receipt.json
```

Omit `--verify` for a fresh local receipt on stdout. Binary hashes and
tool names are part of the receipt. A locally rebuilt tool can change
the receipt even when every program has identical semantics.

For one local input add `--source /absolute/path/example.spx` and omit
the corpus receipt. Optionally add `--artifact /absolute/path/app.wasm`
to require exact equality with a separately held file. Replay always
rebuilds. No receipt is written on refusal. See the [recursive
example](cases/countdown.spx) and [lazy example](cases/lazy.spx).

## Admission and evidence

[Replay](replay.py) invokes `fmt --check` and `graph` on one private copy and
builds it twice, with `build --target wasm --certify` and with `build --target
wasm`. With `--certify` every `i64` operation is a call of its host import. The
checks of the serialized source model, the changed inputs and the guard edits use
that module. The plain module computes inline. Lean checks that it decodes to the
image that the lowering generates for the same source, that its measured outcome
is that of every finite source evaluation, and, with a rank, that it terminates.
Both modules must give the same outcome and depth in Node. A file given with
`--artifact` must equal one of the two.
[Reification](reify.py) resolves graph-v10
identities to typed parameters, de Bruijn slots and table ordinals.
[Artifact validation](artifacts.py) checks the complete envelope and
type-checks the instruction stream before running the unmodified module
with its exact, template-checked JavaScript in Node. The Lean program
uses literal source bytes, module bytes and observed results. It checks
the positive cases and changed inputs by ordinary kernel reduction.
The proof inventory disallows extra axioms beyond `propext`,
`Classical.choice` and `Quot.sound`.

The replay profile requires an ASCII scalar module with explicit stable
IDs, a zero-argument `app.main` returning `i64` and no contracts, effects
or ownership. The renderer supports initial let chains in each function
with distinct local and parameter names, and a restricted identifier
and integer spelling grammar. Arbitrarily nested lets are covered by
the symbolic theorem. Input source is bounded to 64 KiB, the Wasm file
to 1 MiB. Replay uses 256 units of fuel separately for rendering,
encoding, derivation height, symbolic nesting and decoded execution.
Those measures differ from the actual Wasm call-depth counter.
The runtime depth-limit status
is outside the arithmetic theorem and fails admission.
The model lowers every call to a call. The compiler now lowers a
[direct self tail call](../../docs/SELF-TAIL-CALLS-V1.md) to a loop,
so replay refuses such a module. The next section covers the source meaning
of that loop.

## Self tail calls

[SelfTail](SelfTail.lean) models the loop that replaces a direct self tail
call. `selfTail` states, for every Kernel-0 program, function, argument list
and finite result, that the loop has the result exactly when the ordinary
function body has it. The result is a value or the first arithmetic fault.
`selfTailCall` carries this to a call expression. `assign_simultaneous` proves
that popping the evaluated arguments into the parameters, last one first, sets
all parameters at once.

This file is a theorem about the model. It does not read a Wasm or C file, and
replay still refuses a module with such a call. It covers `i64` and `bool`
without `requires`, `match` and `return`, and says nothing about depth limits
or endless loops. The file is not part of the replay receipts. Check it alone:

```sh
cat proofs/kernel0-lean/Kernel0.lean proofs/wasm-arithmetic/Host.lean \
  proofs/kernel-stack/Eval.lean proofs/kernel-stack/SelfTail.lean \
  > "$SCRATCH/SelfTail.lean"
"$LEAN" -j1 "$SCRATCH/SelfTail.lean"
```

The last three lines must name no axiom except `propext`, `Quot.sound` and
`Classical.choice`.

## Inline arithmetic

A plain build computes `i64` add, subtract, multiply, divide, remainder and
negate inside the module and calls the import only for a fault.

1. [Inline](core/Inline.lean) states the emitted tests as functions of 64-bit
   words. `binary` and `unary` prove for all operands that a test holds exactly
   when the import fails, with the listed code, and that otherwise the inline
   result is the result of the import.
2. [Blocks](core/Blocks.lean) lists the instructions of both forms. A `Way` is
   either the import or the first of three scratch locals.
3. [BlockRuns](core/BlockRuns.lean) proves for all operands that the
   instructions leave the source result or stop with the arithmetic code of the
   source, never with a trap, and change no live binding.
4. [Allocate](core/Allocate.lean) and [Build](core/Build.lean) take the way and
   place the scratch locals after all bindings, in functions with `i64`
   arithmetic only. `Build.image P main true` is the image of a plain build.

The simulation, totality, writer and resource theorems hold for both images.
Their statements have one more implicit argument, `inline`, and no new
assumption. The symbolic stack model, its byte encoder and the receipts of
`--certify` cover the certified form only.

## Limits

The unranked simulation assumes a finite derivation. It gives no
termination guarantee for arbitrary recursive programs, no equivalence
proof for parsing or graph projection, and no theorem about the real
Wasm engine, native code, memory, effects, ownership or cleanup.
