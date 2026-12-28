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

## Deriving binding bounds from writes (#3176)

[RangeDecision.stored](RangeDecision.lean) connects a complete inventory
of writes to the actual operands of a skipped check in the model. The
operands can come from different snapshots of the same execution. If
the model selects a raw operation, its decoded word result equals the
successful checked result. A separate theorem covers the increment
immediately after a strict guard. That increment is safe even if other
writes prevent using a narrow interval elsewhere.

[RangeWrites](RangeWrites.lean) starts with an empty store and records
inputs, initializers, updates, counter steps and copies. Each successful
right-hand side reads one snapshot. Earlier states remain available for
checking earlier reads. [RangeInference](RangeInference.lean) proves
that every reported interval covers the possible values and every
cache entry remains valid after any finite sequence of queries. The
proof covers provisional entries on cycles. It does not assume the
enclosure it is checking.

### Mapping binding queries to the compiler

For each integer type in one function, map distinct HIR `ValueId`s to
distinct natural numbers. In [RangeBinding.lean](RangeBinding.lean),
`expr` marks entry to `Intervals::of` in
[`ranges.rs`](../../../src/wasm/ranges.rs). Depth 48 still evaluates the
expression. Beyond it the result is the full type. Arithmetic operands
and uncached definitions add one level. A copy looks up its counter
directly through `of_binding`, without an extra expression check.
Parameters, pattern bindings and opaque expressions allow the full type.

For an ordinary local, `writes` starts with its initializer and joins
every assignment in traversal order. The cache passes from left to right.
A definition in progress gets the full type until its result replaces
that entry. `Reach` describes successful values independently of this
cache. It permits reads from any finite derivation, even across mutually
exclusive branches. A counter permits its initial value and any finite
sequence of guarded increments with varying limits. A copy sees the
pre-step value. Its bound follows because the relation also admits the
successor, even if that iteration exits before incrementing.

### Limits of the comparison

The mapping assumes well-typed HIR, complete write collection, correct
identities and a faithful guard and copy classification. The tighter
counter rule needs a known initializer, a sole guarded increment and no
reassignment of the copy. The increment itself can be safe even with
other writes. The model's separate recursion fuel returns the full type
on exhaustion. Rust has no such fuel, so matching its precise intervals
requires enough fuel and the same query order. The final arithmetic
decision uses the **unclipped** transfer on the operand intervals.
Clipping a nested result describes successful executions only. It cannot
justify skipping that result's own check. The model does not establish
Rust traversal completeness, cache implementation equivalence or emitted
module correctness.

### Reproduce the binding checks

After compiling the #3172 and #3173 Lean files above, run

```sh
for unit in RangeHistory RangeBinding RangeInference RangeWrites RangeDecision RangeBindingExamples
do
  lean -j1 -o "$scratch/$unit.olean" "$unit.lean" || exit 1
done
rustc --edition 2021 --test range_bindings.rs --extern "semaprax=$rlib" \
  -L "dependency=$deps" -o "$scratch/range_bindings"
"$scratch/range_bindings" --test-threads=1
```

Lean 4.34.0 checked 20 printed results with dependencies limited to
`propext`, `Classical.choice` and `Quot.sound`, plus 18 executable
[model controls](RangeBindingExamples.lean). The [Rust replay](range_bindings.rs)
passed all seven tests with the `4ccc35f04` library, including both
tests from the production module. The last literal in a chain of
47 locals remained visible at depth 48. A chain of 48 reached the
cutoff and retained the check. Removing a decisive write to an integer
extreme from a comparison program changed a checked operation to raw.
A nested write in an initializer still protected the original program.
These cases use independently constructed model inventories.

## Replay from checked programs (#3177)

[The exporter](range_capture.rs) checks and resolves each [source](range_fixtures.py)
with the compiler library. A [separate walk](range_walk.rs) tracks lexical
scope, value IDs and expression IDs. It collects each block's writes in
statement order, including both branches and nested initializers. The
exporter assigns local numbers, recognizes guarded steps and compares
the inventory with the raw operation IDs returned by the production
`cannot_fail`. Only fixed Lean syntax, numbers and booleans cross the
text boundary. No HIR names or source fragments are interpolated.

[RangeReplay](RangeReplay.lean) starts with an empty cache per function
and visits the operands of each operation in order, even for a guarded
step. For accepted rows, `verified_safe` proves that a raw operation
is valid and fits its type given reachable operands. A marked step
additionally requires the actual strict comparison and unit increment.
The theorem does not prove that the extractor found every write, that
the guard holds at runtime or that the Rust walker has the same order.
The replay tests those decisions on closed scalar programs with a
single integer type for bindings and arithmetic. It excludes parameters,
contracts, calls and projected places. It has no role in receipt admission.

With the matching compiler library and the Lean outputs above, run

```sh
lean -j1 -o "$scratch/RangeReplay.olean" RangeReplay.lean &&
rustc --edition 2021 --test range_capture.rs --extern "semaprax=$rlib" \
  -L "dependency=$deps" -o "$scratch/range_capture" &&
python3 -IB range_capture.py "$scratch/range_capture" "$scratch/Captured.lean" &&
lean -j1 "$scratch/Captured.lean"
```

With the same `4ccc35f04` library, all three focused Rust tests passed.
A valid function containing a call was refused by the walker. Altered
HIR with duplicate identities, a missing target or a local escaping
its block also failed. Lean 4.34.0 checked all 50 generated guards.
The 16 functions agreed on 33 decisions. Flipping each decision alone
failed replay, as did deleting the maximum signed store while retaining
the original decision. Warming the cache of the first local changed
the final addition in a 48-local chain from checked to raw. In both
integer types, an extra counter or copy write kept the step raw and
restored the check on the copied value's increment.

The generated Lean file had SHA-256
`d65a3eaaaf4ed59ea26995c37395039b8a402b81903aa794a4acd3d34ac3dfcc`.
The [runner](range_capture.py) pins each function's expected result
independently of the model.
