# Prove a fixed-length scalar fold

[The fold checker](prove_fold.py) answers one question about a selected
function. Given any seed between zero and the modulus minus one, will
the arithmetic finish without overflow, and what is the exact result?

In the [serial example](../../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx)
the modulus is 2³². Over that domain, after 12 million steps the result
is exactly

```text
(2087100417 × seed + 4161258112) mod 4294967296
```

The two benchmark seeds, 1 and 17, therefore return 1,953,391,233 and
987,259,537. This claim covers all 2³² seeds in the stated interval.
The source also accepts other signed inputs. Those inputs are outside
this proof. A sufficiently large positive seed can overflow on the
first multiplication.

For a function with written contracts, [check the entire module](VERIFY-CONTRACTS.md#bounded-affine-loops) to include callers and ordered contract checks.

## Check and replay

Use Python 3.11 or later, a trusted absolute compiler path in `SPX` and
an existing private directory in `TMPDIR`. Choose a fresh receipt path.

```sh
set -- --compiler "$SPX" --scratch "$TMPDIR" --root folds.fold \
  --source benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx
python3 -IB scripts/graph_review/prove_fold.py "$@" > "$TMPDIR/fold.json"
python3 -IB scripts/graph_review/prove_fold.py "$@" --verify "$TMPDIR/fold.json"
```

Exit 0 returns a `semaprax.affine-fold.v1` receipt. The `proof` fields
are decimal strings to preserve integer precision. The receipt binds
source bytes, the full compiler graph, compiler bytes and checker files.
Replay regenerates the receipt before comparing exact bytes. A refusal
exits 2 with no receipt, including for stale inputs, an unsupported shape,
a possible overflow or an insufficient `--max-bytes` budget.

## Why the formula holds

The [graph recognizer](fold_shape.py) matches the selected explicit,
pure, contract-free `i64` function by its persistent ID in a v15 module.
It checks both mutable locals, the loop condition, all reads and write
targets by resolved identity, the decrement, the exact update and the
returned binding. It allows either declaration order. It excludes other
statements, field access and calls in the fold.

Write `m` for the positive modulus, `a` for the nonnegative multiplier
and `n` for the fixed counter in 0 through 2²⁴. With `t` steps remaining,
one step maps `(x, t)` to `((a × x + t − 1) mod m, t − 1)`.
The counter decreases from a positive value, so the subtraction is safe.
For a nonempty loop, the product is at most `(m − 1) × a` and the sum
at most `(m − 1) × a + n − 1`. Both are nonnegative. The checker
requires that maximum sum to fit signed 64 bits. Remainder by `m` then
restores the seed interval, establishing the invariant for the next step.
An empty loop returns the seed without doing arithmetic.

The [coefficient calculation](fold_math.py) represents a block of
`k` steps by the map `(x, t) → ((A × x + B × t + C) mod m, t − k)`.
Composing two blocks substitutes the first output into the second input.
Repeated squaring computes the block for `n` in logarithmically many
compositions using Python integers. Substituting `t = n` gives the
reported scale and offset. The [tests](test_prove_fold.py) compare the
formula with direct iteration for every seed in several small domains.

For a [fixed increment](../../benchmarks/bend2-law-v1/fixtures/fixed-fold-v1/plain.spx),
use the same command with `--source benchmarks/bend2-law-v1/fixtures/fixed-fold-v1/plain.spx`.
The loop still decrements the counter but adds a nonnegative literal
`c` in place of the counter. One step has `B = 0` and `C = c mod m`.
For a nonempty loop the checker bounds the original sum by
`(m − 1) × a + c` before reduction. Zero remains a conservative lower
bound. Only this form records the decimal string `proof.increment`,
including `"0"` when the update adds zero.

The proof trusts the compiler graph and the checker. It grants no
authority, verifies no callers or scheduler, and makes no claim about
machine code, available fuel or wall time. It does not change program
acceptance, remove runtime checks or supply a compiler optimization hint.
