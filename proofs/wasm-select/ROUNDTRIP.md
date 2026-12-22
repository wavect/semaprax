# Selector byte round trips for arbitrary expression trees

[The five concrete export proofs](STACK.md) connect actual bytes to checked
graphs. They verify the decoder separately for each emitted expression. The
[new proof](RoundTrip.lean) connects the model encoder to the same executable
decoder and stack machine **for every encodable selector tree**.

A tree may read argument 0 or 1, use a literal from 0 through 63, or select
between two trees after comparing two trees. All four children may themselves
be selections. The six comparisons are equality, inequality and the four
signed ordering relations. The bound on literals is important. An i64
constant encoded as a single signed LEB byte uses bit 6 as its sign bit.
The model encoder emits one immediate, so the theorem excludes 64 even when
it appears only in an untaken branch.

## Proof obligations

1. `parse_prefix` uses structural induction. If parsing a suffix with its own
   fuel budget returns a continuation and leaves some bytes untouched,
   prepending the expression's encoding and adding its byte length to the
   budget produces the corresponding instructions followed by that same
   continuation. The same bytes remain untouched. This handles both the
   end of input and the two different delimiters for conditional arms.
2. `parse_encode` specializes the suffix to empty input. Exactly the
   fuel supplied by the existing decoder, encoded length plus one, suffices.
3. `decode_helper` proves that the fixed wrapper, prologue and epilogue
   around those bytes decode correctly, including the global, local and
   helper indices. `returns` then applies the [stack proof](Stack.lean).
   For every pair of 64-bit arguments and every incoming 32-bit depth,
   execution succeeds with one i64 equal to the expression's denotation
   and restores depth to zero.

Examples check the largest single-byte nonnegative literal, the first
excluded value and an overlong immediate. Two executions exercise nested
selections on both sides of a comparison, including the signed value −1.
A malformed untaken arm is outside the admissible grammar and fails decoding.
A truncated helper fails as well.

## Reproduce

From the repository root, use Lean 4.34.0 and an existing private directory
on the external SSD. The combined file contains the exact definitions used
by the earlier proof, followed by the new theorems and examples.

```sh
(
  set -e
  cd proofs/wasm-select
  cat Reachable.lean WasmExpr.lean Stack.lean RoundTrip.lean > "$SCRATCH/Check.lean"
  "$LEAN" -j1 "$SCRATCH/Check.lean"
)
```

The two printed `SelectorRoundTrip` inventories contain only `propext`,
`Classical.choice` and `Quot.sound`. This check needs no solver, Python
decoder, Node process or compilation of SEMAPRAX.

## Scope

The mathematical result has no fixture count, nesting limit or 512-byte
budget. The [concrete replay](stack_replay.py) retains its own admission
limits. The theorem concerns the Lean expression encoder, the specific
function-body envelope and modeled execution semantics. It makes no claim
that arbitrary production lowering emits that encoding, that all module
sections are valid or that graph projection and the host runtime are
correct. It requires no new machine artifacts and supplies no fresh
evidence of production compiler execution.
