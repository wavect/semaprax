# Discounted cash flows

[The checked consumer](src/app.spx) imports [a pure numerical module](src/cash.spx).
Pass a borrowed vector of 1 to 33 cash flows, each in the same unit. The
first occurs now. Later entries are one period apart. A rate is a fraction
per period, so 0.1 represents 10%. Each amount must be finite and at most
1,000,000 in magnitude. Rates must fall in the closed interval [−0.99, 10].

| Call | Meaning of a successful value |
| --- | --- |
| `npv(flows, rate)` | Sum of each amount divided by (1 + rate) raised to its period number. The implementation works backwards and leaves the first amount undiscounted |
| `factor(rate, periods)` | Equal end-of-period payment per unit of present value, over 1 to 32 periods. Summing discount weights avoids subtracting two nearly equal values near rate zero |
| `solve(flows, low, high, budget)` | One approximate rate inside the caller's bracket. The residual is the signed present value at that rate |

Read `status` before using `value`. All three functions return an `Estimate`.

| Status | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Invalid input, unordered interval or budget outside 0 to 64 |
| 2 | All flows zero or both endpoints evaluate to zero. The bracket is ambiguous |
| 3 | Equal nonzero signs at the endpoints. This does not exclude roots inside the interval |
| 4 | Budget exhausted. The value and residual describe the last probe, or the left endpoint with zero iterations |

An endpoint that evaluates to zero needs no iterations. Otherwise each
iteration evaluates one midpoint. The solver stops when the computed
residual is zero, or when the interval is at most 1e-10 wide and the
absolute residual is at most 1e-8. Order the endpoints before the call.
For flows [−100, 230, −132], the example selects 0.1 and 0.2 with different
brackets. No uniqueness follows from one success.

The module uses binary64 throughout. It does not round to currency units.
Cancellation and underflow can turn a small residual into a computed zero.
Use an appropriate decimal policy for posting actual amounts. Bisection
takes O(n × (budget + 1)) time and constant extra storage for n flows.

## Reproduce the comparison

Run from this directory. The [80-digit Decimal reference](reference.py)
calculates each discounted term independently. The consumer checks the
same cases, including zero and negative rates, a near-zero factor and
non-convergence. The rate tolerance in those cases is 1e-9 and the
absolute residual tolerance is 1e-8. These are fixture tolerances.

```sh
python3 -B reference.py
semaprax test .
semaprax run .
semaprax run . --native
semaprax build . --target web -o "$WORK/site"
```

Use a new output directory under an existing scratch directory named by
`WORK`. The two run commands return 0. In the generated Web package, load
`app.wasm` with `instantiateBytes` from `semaprax.js` and check that
`instance.exports.semaprax_main()` returns `0n`. The local comparison ran
that entry twice in Node.
