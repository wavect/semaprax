# Decoded Wasm expression execution

The [wrapper proof](REACHABLE.md) abstracted one expression as a function
of two arguments. This [additional replay](stack_replay.py) repeats those
checks and makes the full extracted wrapper and helper bytes the two program
inputs to [SelectorStack.run](Stack.lean). Neither a proposed expression tree
nor an evaluator is passed to the machine.

The Lean parser consumes the variable-length region between the helper's
fixed entry and exit sequences. It decodes reads of argument 0 or 1,
canonical single-byte nonnegative i64 constants through 63, six i64
comparisons and nested if/else/end blocks returning i64. Each comparison
pops two i64 values in Wasm order and pushes an i32 condition. Both arms
must decode. The interpreter runs only the selected arm with a fresh operand
stack, checks its single i64 result and continues on the preserved outer
stack. The old abstract body instruction is explicitly refused. The
wrapper and outer sequences use the existing instruction semantics.

## What the proof checks

1. `lower_correct` proves by structural induction that for **any** model
   expression, continuation, incoming operand stack and pair of arguments,
   executing its instruction sequence acts like pushing its denotation and
   running the continuation. This lemma concerns the instruction sequence
   constructor. It does not assert that every expression can be encoded.
2. Each generated proof checks that the actual wrapper and helper decode to
   the required sequences. `returns` links this byte check to execution,
   including the wrapper reset, argument transfer, guard and depth restore.
   For every pair of 64-bit inputs and every initial 32-bit depth, the
   resulting state has one return value equal to the separately reified
   checked graph and depth zero.
3. For each artifact, ten malformed expression bodies must fail Lean
   decoding. Six more must decode but fail execution on the specified test
   inputs. The controls include an unsupported opcode in an untaken arm,
   overlong constants, stack underflow, an i64 condition, a comparison
   result left as i32 and wrong branch arity. These are execution checks,
   separate from the complete Wasm validator.
4. An inverted comparison is a valid instruction. Lean executes both
   original and changed bytes at the solver's witness and checks the exact
   two distinct i64 bit patterns observed by Node. The original must equal
   the graph result.

## Reproduce

Use the trusted tool paths and private scratch directory in
[the scalar selection setup](README.md). Run each command separately.

```sh
"$PY" -I -B proofs/wasm-select/stack_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" > "$SCRATCH/stack.json"
"$PY" -I -B proofs/wasm-select/stack_replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" --verify "$SCRATCH/stack.json"
```

The [recorded run](stack.json) covers five selectors. Default runs require
the same source, graph and reified AST digests as [the original corpus](receipt.json).
Explicit `--source` selections use the same bounded admission and theorem
checks without the default corpus comparison. Byte-for-byte verification
requires identical tool and proof inputs. The receipt records the Lean
version, exact axiom inventory and proof source hash. Each of the five
recorded stack theorems lists only `propext`, `Classical.choice` and
`Quot.sound`. Other sources may require native evaluation axioms for
`bv_decide`, which the driver allows only under that case's generated name.

The proof still trusts module extraction, source-to-graph projection, ABI,
the modeled instruction semantics, Lean and the reported axioms. The solver supplies concrete witnesses, checked again by Lean.
The tests also depend on Node and the local host. No theorem covers arbitrary
module sections, other exports, other backends or general compiler correctness.
