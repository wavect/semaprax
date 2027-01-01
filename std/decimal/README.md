# Bounded signed decimals

This Partial alloc-tier package passed focused checks on the interpreter,
native C11 at `-O0` and `-O2`, and Core Wasm on Node (#3867). The checks
compare signed operations and rounding with an independent integer reference.

`std.decimal` does exact signed decimal arithmetic on ASCII text, with the scale
and the rounding policy of each result given by the caller. It is ordinary
checked source with no effects, no floating point and no machine-integer limit
on a value. Use it from an `owned-data-api.v1` project with
`std.decimal = "^0.1.0"` in `[dependencies]`. [examples.spx](src/examples.spx)
is a complete caller. For unsigned integers of unrestricted length see
`std.int.decimal`.

Operands are `borrow Slice<u8>`; `scale` and `rounding` are `i64`.

| Function | Result |
| --- | --- |
| `parse(text, scale, rounding)` | `Decimal { text, fault }` in canonical form |
| `add`, `subtract`, `multiply`, `divide` `(left, right, scale, rounding)` | `Decimal`, computed exactly and rounded once |
| `order(left, right)` | `i64` -1, 0 or 1 by value; requires admitted operands |
| `inspect(text)` | `usize` 0 for an admitted decimal, else fault 1 or 2 |
| `is_canonical(text)` | `bool` |
| `scale_of(text)` | `i64` fraction digits written; requires an admitted operand |

## Text

An admitted decimal is an optional `-`, at least one digit, and optionally a
point followed by at least one digit. A `+`, an exponent, spaces, separators and
a bare leading or trailing point are refused. Leading zeros and `-0` are admitted
as input.

A result is always canonical: exactly `scale` fraction digits, no point at scale
0, no redundant leading zero, and never a negative zero. `1.5` and `1.50` are both
canonical, at scales 1 and 2, and `order` finds them equal.

## Rounding

| Policy | Meaning | 2.5 | -2.5 |
| --- | --- | ---: | ---: |
| 0 | Exact, or fault 5 | fault | fault |
| 1 | Toward zero | 2 | -2 |
| 2 | Away from zero | 3 | -3 |
| 3 | Nearest, ties away from zero | 3 | -3 |
| 4 | Nearest, ties to even | 2 | -2 |
| 5 | Toward negative infinity | 2 | -3 |
| 6 | Toward positive infinity | 3 | -2 |

## Faults

A fault always comes with empty text. Malformed `order` and `scale_of` operands
fail their checked `requires` instead.

| Code | Meaning |
| --- | --- |
| 1 | Malformed text |
| 2 | An operand or result exceeds the digit limit |
| 3 | Scale outside 0..63 or rounding outside 0..6 |
| 4 | Division by zero, including `0 / 0` and `-0.0` |
| 5 | The result is inexact under policy 0 |

## Limits

- A value has at most 64 digits, counting both sides of the point and leading
  zeros. Text over 66 bytes is refused without being scanned. Results obey the
  same limit, so every successful result is a valid operand.
- Each operation makes two allocations: at most 192 bytes of digits and 66 bytes
  of text.
- Multiplication visits at most 4,096 digit pairs. Division visits at most one
  divisor width, twice, for each of at most 191 positions.
- Operations allocate, so they cannot be called in a `while` loop (`SPX-T267`).
  One execution path admits 32 allocations, which leaves 16 operations. This
  excludes summing a column of values in a loop.
- The interpreter's default step budget suits ordinary amounts. Raise
  `--max-steps` for many operations near 64 digits.

## Targets

The interpreter, native C11 and Core Wasm are claimed for private Project code.
There is no public Web export: `Decimal` owns `Bytes`, so a browser caller needs
its own exported wrapper. The standalone `internal-strings-v1` and text toolkit
profiles are not covered.

Exponents, locale formatting, currency, square roots, remainders and values over
64 digits are outside this package.

## Evidence

```sh
cargo test --locked -p semaprax --test project standard_library::decimal::signed
```

The signed cases compare each engine with `i128` fractions rounded in Rust, and
with algebraic identities for values too wide for `i128`. The package's own
examples and tests run through
`standard_library::decimal::signed_decimal_executes_on_all_three_backends`.
