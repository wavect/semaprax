### Numeric functions

| Function | Signature |
| --- | --- |
| `i64_bit_and`, `i64_bit_or`, `i64_bit_xor` | `(a: i64, b: i64) -> i64`; the operators `&`, `\|`, `^`, `~`, `<<` and `>>` mean these functions on declared `i64` operands ([precedence](NUMERIC-FUNCTIONS-V1.md#bit-operators)) |
| `i64_bit_not` | `(value: i64) -> i64` |
| `i64_shl`, `i64_shr`, `i64_ushr` | `(value: i64, count: i64) -> i64` left / arithmetic right / logical right; a count outside `0..=63` fails with `semaprax.convert.v1` code 1 |
| `i64_min`, `i64_max` | `(a: i64, b: i64) -> i64` |
| `i64_abs` | `(value: i64) -> i64`; the minimum value fails with `semaprax.arithmetic.v1` code 8 |
| `i64_from_char` | `(value: char) -> i64` scalar value; never fails |
| `f64_sqrt`, `f64_floor`, `f64_ceil`, `f64_trunc`, `f64_abs` | `(value: f64) -> f64`; never fails; the root of a negative value is NaN |
