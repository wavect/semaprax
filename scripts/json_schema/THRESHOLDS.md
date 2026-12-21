# Exact number bounds in generated validators

The [generator](README.md) with `--extended` accepts signed 64-bit integer
literals for `minimum`, `exclusiveMinimum`, `maximum` and `exclusiveMaximum`.
For a `number` instance the comparison uses every decimal digit, including
when the value is fractional or outside the signed 64-bit range.

For example, the schema `{"minimum":-1,"exclusiveMaximum":5}` accepts
`-1.00` and `4.999999999999999999`. It rejects `-1.000000000000000001`
and `50e-1`. The string `"10"` passes because numeric rules apply only to
numbers. Add `"type":"number"` to require a number. The separate `integer`
profile retains the [exact signed 64-bit reader](../../examples/json-integer/src/exact.spx).
A positive integer `multipleOf` still requires an explicitly integral
numeric domain. The default profile keeps its previous keyword restrictions.

## Comparison

After full [document validation](../../docs/STRICT-JSON-SCAN-V1.md), the
generated caller checks the value kind and passes the number's start
position to [compare_number](thresholds.py). Its result is −1, 0 or 1 for
a value below, equal to or above the bound. The helper assumes a validated
number at that position. Call `validate` on untrusted input.

For a nonzero number, its decimal order is the count of significant
mantissa digits (including trailing zeroes) minus the number of digits
after the point, plus the signed exponent. For example, `0.00120e4`
has order 3 − 5 + 4 = 2. Compare that order with the digit count of
the bound's magnitude. If the widths agree, compare significant digits
from the left, padding the shorter sequence with zeroes. This makes
`0.00120e4` equal to 12 and preserves any nonzero tail. Zero, including
negative zero, and opposite signs are handled separately. Two negatives
reverse the magnitude comparison.

The bound stays nonpositive during digit extraction, so the signed
minimum never needs negation. The largest divisor is 10¹⁸. The existing
`json.exact.exponent` caps the exponent magnitude at the document byte
length plus 19. Even the largest possible opposing shift in that document
cannot bring a larger exponent back within a nonzero bound's 1–19 digits.
The generated comparison uses scalar state, no floating-point conversion
and no loop proportional to the exponent value. Input size, scanner depth
and execution budgets still apply.

## Focused replay

Set `SPX` to an absolute compiler path and `TMPDIR` to a private scratch
directory. Set `SPX_RLIB` to its matching library in the build's `deps`
directory to include private native C11 and Core Wasm replays. These
also require `rustc`, `cc` and Node. From the repository root run

```sh
python3 -B -I -m unittest discover -s scripts/json_schema -p test_thresholds.py -v
```

[The tests](test_thresholds.py) check schema refusals and generated
source. With `SPX`, they also check canonical formatting, semantic query
results and an interpreter replay. The same 46 probes run on each selected
target. They cover 32 comparisons against Python's exact `Decimal`, three
explicit cases beyond its exponent range and 11 calls through the public
validator. An omitted `SPX` skips the generated Project test.
