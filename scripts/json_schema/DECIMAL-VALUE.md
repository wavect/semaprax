# Exact decimals in structural validators

The [decimal module](decimal_value.spx) implements number ordering,
mathematical integrality and decimal `multipleOf` on borrowed JSON bytes.
It uses only scalar state. For example, `9007199254740993` compares
greater than `9007199254740992.0`, `1e308` is integral, and `0.3` is a
multiple of `0.1` while `0.30000000000000001` fails that rule.

## Caller responsibilities

Call [strict_end](../../docs/STRICT-JSON-SCAN-V1.md) on the complete
document first, using a depth limit of 32 and decoded duplicate rejection.
The structural profile bounds each instance and each embedded schema
value at 4,096 bytes. Keep the validated byte view unchanged. Pass only
the start offsets of numeric values to the three numeric operations.

`json.decimal.within_domain(input)` checks the written exponent of
**every number** in the validated document, even in a branch that no
schema keyword inspects. The magnitude must be at most 10,000, including
for zero. The scan skips quoted strings and keys, accepts leading zeros
in the exponent, and stops accumulating after the first excessive digit.
The [schema reader](structural.py) checks the written exponents of embedded
values separately. Reject an unsupported magnitude before running the
numeric rules. A failed preflight says nothing about whether a particular
threshold or equality would hold.

The helper functions trust those preconditions. For example, an exponent
outside the admitted range may be read only in part. The bound applies
to the written exponent, so a valid token may have a larger or smaller
order after accounting for its mantissa. No integer storage limit applies
to the mathematical value itself. Ordinary compiler and execution budgets
still apply.

## Operations

- `json.decimal.compare(a, i, b, j)` returns −1, 0 or 1 for the left value
  below, equal to or above the right. All zeros have the same sign for
  comparison. For nonzero magnitudes, the decimal point's position
  relative to the first nonzero digit plus the written exponent gives
  the order. The order of `0.00120e4` is −2 + 4 = 2. Equal orders need a
  digit comparison, skipping the point and padding the shorter sequence
  with implicit zeroes. Two negative signs reverse the magnitude result.
- `json.decimal.integral(input, pos)` tests mathematical divisibility
  by 1. It accepts both signed zeros, large whole numbers and exact
  cancellations such as `1200e-2`.
- `json.decimal.multiple(input, pos, coefficient, power)` tests divisibility
  by a positive `coefficient × 10^power`. The coefficient has 1–17 decimal
  digits with no trailing zero and the power lies in −10,000…10,000.
  The checked preconditions apply even to a zero dividend. Schema
  admission strips trailing zeroes before enforcing these bounds.
  For example, `0.2500` supplies coefficient 25 and power −2.

### Why bounded remainders suffice

For a nonzero dividend, remove the sign and decimal point, then factor
out every trailing zero. Call the remaining integer A. The quotient is
A times 10 raised to a shift, divided by the divisor coefficient C.
The shift is the dividend exponent minus its fractional digit count,
plus its trailing zero count, minus the divisor power. A negative shift
cannot give an integer because A has no trailing zero.

While scanning digits, retain the running remainder modulo C and save
its value at each nonzero digit. The final saved remainder represents A.
Multiplying a remainder by ten and adding a digit stays below 10¹⁸.
For a nonnegative shift, cancel each available factor of ten against C.
Normalization means C can be divisible by 2 or by 5 but never by both.
Each cancellation divides C by at least two, so the loop takes at most
56 iterations, even for a shift of 20,000. The remaining divisor divides
C, so testing the saved remainder against it gives exactly the same
answer as testing A. No operation constructs a power of ten or performs
work proportional to the magnitude of the exponent.

## Focused replay

Set `SPX` to an absolute path to the matching compiler and `TMPDIR` to
a private scratch directory. From the repository root run

```sh
python3 -B -I -m unittest discover -s scripts/json_schema -p test_decimal_value.py -v
```

[The interpreter test](test_decimal_value.py) builds a temporary Project,
checks canonical formatting, and queries the persistent identities and
effects of all four entry points. It checks 18 pairs in both directions,
16 integrality cases and 27 divisibility cases against exact Python
fractions. Nine further documents exercise preflight, including strings
containing apparent exponents and long digit runs. Five invalid divisor
calls exercise the checked contract. The Project test skips if `SPX` is
absent.
