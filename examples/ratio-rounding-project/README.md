# Round a signed ratio exactly

[The rounding module](src/rounding.spx) accepts two signed `i64` values
`n` and `d` and returns one `i64`. Both denominator signs are valid.
The [entry](src/app.spx) returns zero when all four answers for `7 / -2`
match the table.

| Stable ID | Rule | `7 / -2` | `-5 / 2` | `-5 / -2` |
| --- | --- | ---: | ---: | ---: |
| `ratio.floor` | Toward negative infinity | -4 | -3 | 2 |
| `ratio.ceiling` | Toward positive infinity | -3 | -2 | 3 |
| `ratio.trunc` | Toward zero | -3 | -2 | 2 |
| `ratio.nearest_even` | Nearest integer, choosing the even neighbor on a tie | -4 | -2 | 2 |

Every function checks two preconditions before division or remainder.
Zero denominators are undefined. The quotient of `MIN / -1` is one above
`MAX`. Both cases fail with `semaprax.contract.v1` code 1. Here `MIN`
is −2⁶³ and `MAX` is 2⁶³ − 1. All other pairs are in range, including
`MIN / MIN` and `MIN / 1`.

## Import the module

Copy `src/rounding.spx` into a [scalar Project](../../docs/PROJECT-MANIFEST-V1.md),
include it in the sorted sources as in [this manifest](semaprax.toml),
and import the operations you need after your module declaration.

```text
use function @id("ratio.nearest_even") from ratio.rounding as nearest_even;
```

For example, `nearest_even(-5, 2)` returns `-2`. This pure example
needs no dependencies or capabilities. The four web exports take and
return signed 64-bit JavaScript `bigint` values through the generated
scalar binding. See [the Wasm check](wasm.mjs) for the result shape.

## Why the extremes work

Checked integer division gives a quotient `q` truncated toward zero and
a remainder `r`. Only a nonzero remainder can require a step away from
zero. In that case the denominator has magnitude at least two, so the
step fits. The operand signs determine its direction even when `q` is zero.

For nearest rounding, the distances to the two neighbors in numerator
units are `|r|` and `|d| − |r|`. Store both negated. Only positive
values need negation, so even `d = MIN` fits. The difference
`gap = -|d| - (-|r|)` lies between `MIN` and −1 because `|r| < |d|`.
A more negative `rest = -|r|` means the next neighbor is nearer. On
equality, step only if `q % 2 != 0`, which also handles negative odd
quotients. No floating-point conversion or doubling of `r` is needed.

## Reproduce the focused checks

From the repository root, set `SPX` to an absolute path to the trusted
compiler and `TMPDIR` to private absolute scratch space. Use Python 3.11+
with assertions enabled, Node 24 and the native C toolchain.

```sh
export SPX TMPDIR
project=examples/ratio-rounding-project
"$SPX" query "$project" --id ratio. --json
"$SPX" test "$project"
python3 "$project/verify.py"
```

[The verifier](verify.py) checks formatting, graph identity after relocation,
import edges, effects, and `SPX-T205` for a Boolean denominator. It builds
the original entry and generates additional callers in scratch using the
same provider. Python's exact `Fraction` supplies the four expected results
for each pair. The interpreter and native executable check 91 pairs,
including both signs around the halfway point for a `MIN` denominator.
Node runs the freshly compiled Core Wasm exports on 8,493 pairs, including
every numerator from −64 to 64 and every nonzero denominator from −32 to
32. All three routes also check eight precondition failures, one per
mode for each refused input `7 / 0` and `MIN / -1`.
