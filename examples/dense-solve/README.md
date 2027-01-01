# Small dense linear systems

This reusable source example has no external numerical dependencies.

[The library](src/solve.spx) solves `A x = b` for 1 to 16 unknowns.
[The consumer](src/cases.spx) imports it by stable ID, and
[the project tests](src/tests.spx) check each outcome.

```sh
semaprax run examples/dense-solve
semaprax test examples/dense-solve
```

`run` prints `1005167`. The leading 1 precedes the status of six systems (row
exchange, its rescaled copy, near-singular, wrong dimension, overflow,
unreachable tolerance).

## Use

Add `src/solve.spx` to the sources of a Project without a `profile`. Import the
function `dense.solve.solve` and the type `dense.solve.solution`.

`solve(n, a, b, tolerance)` borrows a row-major `Vec<f64>` of `n * n` cells and a
right side of `n` cells. It never changes them, so a caller can retry with the
same inputs. It has no effects and returns a `Solution`:

| `status` | Meaning | `backward_error` | `rcond` |
| --- | --- | --- | --- |
| 0 | Solved. `x` has `n` cells. | computed | computed |
| 1 | `n` is outside 1 to 16, or a length does not match | -1 | -1 |
| 2 | The tolerance is negative, infinite or NaN | -1 | -1 |
| 3 | `a` or `b` holds an infinity or NaN | -1 | -1 |
| 4 | A computed pivot is exactly zero | -1 | 0 |
| 5 | `rcond` is below `2^-40`, about `9.1e-13` | -1 | computed |
| 6 | The solution or its residual is not finite | -1 | computed |
| 7 | `backward_error` is above the tolerance | computed | computed |

The first matching row in this order wins. `x` is empty for every status but 0.
The bound on `n` is checked before `n * n` is formed.

## Method

1. Each row is multiplied by a power of two that brings its largest magnitude
   into `[1, 2)`. This is exact except where a cell underflows. Multiplying a
   row of both inputs by a power of two therefore gives the same `x`, unless a
   value underflows or overflows.
2. Elimination takes the largest magnitude in the column as pivot. An exact tie
   keeps the lowest row at that stage.
3. `rcond` is `1 / (norm(B) * norm(inverse(B)))` in the infinity norm for the
   scaled matrix `B`. The inverse comes from `n` solves with the computed
   factors, so it is an estimate with rounding, not a proved bound.
4. `backward_error` is the largest `|b - A x| / (sum |A| * max |x| + |b|)` over
   the rows. It reads the original inputs, not the eliminated ones. The row
   scale cancels in the quotient.

## Limits

- Status 4 means an exact zero after rounding. A singular matrix whose
  elimination rounds can get status 5 instead. Neither is a proof about the
  real matrix behind rounded inputs.
- Only rows are scaled. Columns of very different size lower `rcond` and can be
  refused. So can a row whose largest magnitude is below `2^-1022`, because the
  scale stops at `2^1023`.
- The residual is rounded too, by about `(n + 3) * 2^-53`. A tolerance below
  that tests rounding noise. Zero is allowed and demands a computed residual of
  zero.
- A small backward error does not make `x` accurate. The relative error can be
  near `2 * backward_error / rcond`.
- There is no iterative refinement, least squares, complex, sparse or banded
  form, and no reusable factorization.

## Cost

Every admitted input runs all stages, including one that ends with status 4 to 7.

| Stage | Multiply and subtract pairs | Divisions, at most |
| --- | --- | --- |
| Elimination with the right side | `(n^3 - n) / 3` | `n(n - 1) / 2` |
| Back substitution | `n(n - 1) / 2` | `n` |
| Condition estimate | `n^2(n - 1)` | `n^2` |

A singular matrix skips the condition estimate. Scaling, norms and the residual
add work proportional to `n^2`.

Vectors take `n^2 + 5n` cells of 8 bytes in total: `n(n + 1)` for the working
matrix, `n` for the scales, `n` for `x` and `2n` for the condition estimate.

| `n` | Pairs | Cells | Bytes |
| --- | --- | --- | --- |
| 2 | 7 | 14 | 112 |
| 4 | 74 | 36 | 288 |
| 8 | 644 | 104 | 832 |
| 16 | 5320 | 336 | 2688 |

These are upper bounds from the source for arithmetic pairs and vector
payloads. They exclude vector headers, the inputs and allocator overhead.
The local run used 713,420 interpreter steps for the entire 11-system
comparison including printing. Both compiled targets matched its output
byte for byte. The generated 16 by 16 system had a normalized backward
error of 1.08e-16 against the rational reference. The Hilbert system of
size 6 had a smaller backward error of 1.89e-17, yet the largest absolute
solution error was 4.5e-7. The size 12 Hilbert system returned status 5.

## Focused verification

With `SPX` set to the CLI executable, and with Python 3, a C11 compiler and Node:

```sh
python3 examples/dense-solve/verify.py --reference-only
python3 examples/dense-solve/verify.py
```

[The verifier](verify.py) solves each system in exact rational arithmetic, with
no code shared with the library. It bounds the distance to the exact solution
and compares the residual and condition estimate. Its systems include
generated ones up to 16 unknowns, a rescaled one and Hilbert matrices. The
interpreter, native C11 and Core Wasm must print the same bytes. The first
command checks only the reference and needs no compiler.
