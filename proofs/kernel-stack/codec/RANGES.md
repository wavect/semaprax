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

## Word results and first failure (#3173)

[RangeWords](RangeWords.lean) connects a skipped check to the result of
the corresponding [signed](RangeSigned.lean) or [unsigned](RangeUnsigned.lean)
64-bit operation. The proof converts each in-range operand to a word,
operates on the two words, and decodes the result. Lean gives division
and remainder a value at every input. `no_trap` separately excludes a
zero divisor and the signed minimum with −1 on every skipped path.

[RangeStatus](RangeStatus.lean) records a tag for each visited operand.
Each operand either succeeds inside both its declared interval and its
type or fails with an arbitrary code. A failed left child prevents the
right child from contributing any observation. A right failure wins
over any parent operation. For any finite tree, `signed_observation`
and `unsigned_observation` establish equality of the complete tag list
and either the selected code or the returned integer. The reference
checks every operation. The optimized model uses machine words only
where `skip` permits it.

Retained checks assume the arithmetic contract. Overflow on addition,
subtraction or multiplication selects 1, 2 or 3. Division by zero and
division overflow select 4 and 5, and the corresponding remainder
errors select 6 and 7. The result does not verify how the compiler
encodes retained guards, generates code for the surrounding expression
or maps host exceptions to statuses.

The [emission controls](range_words.mjs) use a small [compiler
driver](string_emit.rs). They decode the arithmetic opcodes and direct
calls of the source function, ignoring immediates, and execute each
module. A successful call cannot use an arithmetic import. A refusal
must call the expected import with the expected operands. The host
throws a unique witness so a Wasm trap cannot pass as a refusal.
For unsigned failures the compiler deliberately sends signed witness
operands to the host. For unsigned successes the module compares all
64 bits before returning an i64 flag.

After the #3172 commands above, run

```sh
for unit in RangeStatus RangeSigned RangeUnsigned RangeWords
do
  lean -j1 -o "$scratch/$unit.olean" "$unit.lean" || exit 1
done
rustc --edition 2021 -L "dependency=$deps" --extern "semaprax=$rlib" \
  string_emit.rs -o "$scratch/string_emit"
node range_words.mjs "$scratch/string_emit"
```

Lean 4.34.0 checked all 12 additional results with no axioms beyond
the three listed above. Node v24.15.0 ran 30 modules from the
`26a965b5c` library. Twelve succeeded and 18 refused as expected,
including opposing first faults, a failed child under an unchecked
parent, and overflow after a successful checked division. These runs
use a witness host and the raw scalar emitter. They do not validate
a browser host or establish general compiler correctness.
