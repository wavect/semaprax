# When can Wasm skip an arithmetic check? (#3172)

For any finite expression tree of one integer type, replacing the checks
selected by the [interval model](RangeExpression.lean) preserves its
value or failure. The two specializations are `i64_agreement` and
`usize_agreement` (64-bit unsigned). A leaf can stand for a binding,
literal or opaque computation. If it succeeds, the supplied interval
must contain its value. This hypothesis is essential.

The model follows [the Rust analysis](../../../src/wasm/ranges.rs).

1. `transfer_sound` justifies endpoint addition and subtraction, the
   four [saturating products](RangeProduct.lean), [division](RangeDivision.lean)
   and [remainder](RangeRemainder.lean) truncated toward zero. A product
   clamped to either i128 extreme cannot fit inside either source type.
   A divisor interval reaching zero or a negative number yields no
   optimization for division or remainder.
2. `elision` requires the entire transfer result to fit **before**
   clipping. It proves the operands are legal and their mathematical
   result fits. `clip_sound` only bounds the result of a successful
   operation. It permits a narrower interval for the parent.
3. `enclosure` propagates bounds through the checked tree. `agreement`
   uses them at each skipped check. Both evaluators demand the left
   operand first and propagate a failed child. In `(1 / 0) * 0` the
   multiplication needs no check, but evaluating the expression fails.
4. [Counter traces](RangeCounter.lean) separate the immediate step from
   a claim about a binding's lifetime. After a successful strict guard,
   incrementing a counter cannot overflow if the limit fits. A tighter
   bound on copies requires that only such increments change the counter.
   The trace permits varying limits and prefixes of any finite length,
   including zero steps. It makes no termination claim.

The [Rust replay](range_replay.rs) includes the production analysis
directly and links the corresponding parser and HIR library. It checks
decisions and opcode choices, including negative dividends, a divisor
range containing zero, unsigned saturation and nested failures. It
also runs the module's two loop and assignment tests.

## Reproduce

With Lean 4.34.0, use an empty absolute scratch directory, the matching
compiler rlib and its private Cargo dependency directory. From this
directory run each command in order.

```sh
export LEAN_PATH="$scratch" LEAN_NUM_THREADS=1
for unit in RangeProduct RangeDivision RangeRemainder RangeCounter RangeExpression
do
  lean -j1 -o "$scratch/$unit.olean" "$unit.lean" || exit 1
done
rustc --edition 2021 --test range_replay.rs --extern "semaprax=$rlib" \
  -L "dependency=$deps" -o "$scratch/range_replay"
"$scratch/range_replay" --test-threads=1
```

All 15 printed results used only `propext`, `Classical.choice` and
`Quot.sound` or a subset. The six Rust tests passed against the
`26a965b5c` library. This replay compiles only the small harness with
an existing library.

The model assumes sound binding intervals, correct identification of
the guard and sole assignment, and correct operation selection. It
does not verify Rust traversal, memoization, expression identity, machine
instructions, error codes, host behavior or general translation. It
treats failure as absence of a value. It leaves receipt admission
unchanged and [#2528](https://github.com/wavect/semaprax/issues/2528) open.
