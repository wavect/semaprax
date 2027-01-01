# Numeric Functions v1

Audience: language users, agent authors, and compiler contributors.

Status: bounded implementation with focused local interpreter, native C11
(O0 and O2), and scalar and aggregate Core Wasm verification in
`tests/language/integer_profiles/`. No hosted evidence is claimed. The bit operators are parse-level spellings.

Numeric Functions v1 adds compiler-owned scalar functions, and a few
[provided as source](#provided-functions). The
[bit operators](#bit-operators) are a second spelling of the `i64` functions.

## Bitwise functions on `i64`

| Name | Persistent identity | Signature | Meaning |
| --- | --- | --- | --- |
| `i64_bit_and` | `core.num.i64_bit_and` | `(a: i64, b: i64) -> i64` | Bitwise conjunction |
| `i64_bit_or` | `core.num.i64_bit_or` | `(a: i64, b: i64) -> i64` | Bitwise disjunction |
| `i64_bit_xor` | `core.num.i64_bit_xor` | `(a: i64, b: i64) -> i64` | Bitwise exclusive or |
| `i64_bit_not` | `core.num.i64_bit_not` | `(value: i64) -> i64` | Bitwise complement |
| `i64_shl` | `core.num.i64_shl` | `(value: i64, count: i64) -> i64` | Shift left; high bits are discarded |
| `i64_shr` | `core.num.i64_shr` | `(value: i64, count: i64) -> i64` | Arithmetic shift right; fills with the sign bit |
| `i64_ushr` | `core.num.i64_ushr` | `(value: i64, count: i64) -> i64` | Logical shift right; fills with zeros |

Operands are the 64-bit two's-complement representation of the `i64`. The
four logic functions never fail. `i64_shl` never reports overflow:
`i64_shl(1, 63)` is `-9223372036854775808`.

A shift count must lie in `0..=63`. Any other count, including every negative
count, selects the existing checked status `semaprax.convert.v1` code 1
(class `adapter`, not retryable), because the count does not fit the six-bit
count range. Nothing is masked: Core Wasm alone would reduce the count modulo
64, and C would leave the shift undefined. The count check runs after both
operands evaluate, so an operand's own failure is selected first.

A 32-bit rotation masks its result:

```semaprax
module app.rotate;

@id("app.rotr32")
fn rotr32(value: i64, count: i64) -> i64
    requires value >= 0 && value <= 4294967295
    requires count >= 0 && count <= 32
{
    i64_bit_and(i64_bit_or(i64_ushr(value, count), i64_shl(value, 32 - count)), 4294967295)
}

@id("app.main")
fn main() -> i64
{
    rotr32(1, 1)
}
```

This returns `2147483648`.

## Bit operators

The parser reads an operator as the function it means, and canonical text
prints the function. Contracts, constants and loops accept both spellings.

| Operator | Function | Compound assignment |
| --- | --- | --- |
| `a & b` | `i64_bit_and(a, b)` | `x &= b;` |
| `a \| b` | `i64_bit_or(a, b)` | `x \|= b;` |
| `a ^ b` | `i64_bit_xor(a, b)` | `x ^= b;` |
| `a << n` | `i64_shl(a, n)`, with the count check | `x <<= n;` |
| `a >> n` | `i64_shr(a, n)`, which keeps the sign | `x >>= n;` |
| `~a` | `i64_bit_not(a)` | |

The precedence is Rust's, from tightest to loosest:

1. unary `-`, `!` and `~`, then `as`
2. `*`, `/`, `%`, then `+`, `-`
3. `<<`, `>>`
4. `&`, then `^`, then `|`
5. comparisons, then `&&`, then `||`

So `a & b == c` is `(a & b) == c`, as in Rust, Python, Go and Swift. C reads it
as `a & (b == c)`, which has no type here. No parentheses are required, because
only one reading is valid, and `fmt` prints it as `i64_bit_and(a, b) == c`.
Operators of one level group from the left.

- **Certain types only.** The operand type comes from what the source spells, as
  for [casts](CASTS-V1.md). For `&`, `|` and `^` one certain `i64` operand is
  enough, as in arithmetic; a shift needs a certain `i64` on its left. The
  verifier then checks both operands as in a written call (`SPX-T205`).
  Otherwise `SPX-P106` names the function and asks for a typed binding.
- **`i64` only.** Every other type is refused with `SPX-P106`. The help offers
  `as i64` for `u8`, `usize` and `i32`, and `&&`, `||`, `!=` or `!` for `bool`.
- `<<`, `>>`, `<<=` and `>>=` are written without a space inside. There is no
  `>>>`; the help names `i64_ushr`. `Vec<Vec<i64>>` is unaffected.
- A closure body calls only functions of its file (`SPX-T288`), so an operator
  there belongs in a named function.
- `&` before a value or a type is not an operator. It keeps `SPX-P002`; pass the
  name alone.

### A fixed low-word multiplier

For a fixed multiplier of 31, the following expression returns the
unsigned low word of the mathematical `acc × 31 + n` for any two signed
`i64` inputs. Use it when writing a small standalone module.

```semaprax
let mask = 4294967295;
(acc & mask) * 31 + (n & mask) & mask
```

The two input masks bound the product and sum by 31 × (2³² − 1) and
32 × (2³² − 1) respectively. Both fit in `i64`. Replacing either
operand by its low word preserves the residue, and the final mask
selects that residue. Masking only the final result would leave a
checked overflow at `acc = 9223372036854775807`.

This bound depends on the multiplier. For an arbitrary signed factor
use [`std.num.overflow.wrapping_mul_add_u32`](STANDARD-LIBRARY-V1.md#low-word-multiply-add).
The [standalone comparison](BEND2-REVIEW.md#fixed-multiplier-source-cost)
measures the cost of the two spellings.

## Ordering and magnitude on `i64`

| Name | Persistent identity | Signature | Meaning |
| --- | --- | --- | --- |
| `i64_min` | `core.num.i64_min` | `(a: i64, b: i64) -> i64` | The smaller operand |
| `i64_max` | `core.num.i64_max` | `(a: i64, b: i64) -> i64` | The larger operand |
| `i64_abs` | `core.num.i64_abs` | `(value: i64) -> i64` | Checked magnitude |

| `i64_from_char` | `core.num.i64_from_char` | `(value: char) -> i64` | The Unicode scalar value |

`i64_from_char` never fails: `i64_from_char('a')` is `97`, and
`char_from_i64(i64_from_char(c))` is `c`. `c as i64` spells it
([Casts](CASTS-V1.md)). On Core Wasm it is one `i64.extend_i32_u`.

`i64_min` and `i64_max` never fail. `i64_abs(-9223372036854775808)` has no
`i64` result. It selects `semaprax.arithmetic.v1` code 8, negation overflow,
the status that unary `-` selects for the same value.

`std.core.min`, `std.core.max` and `std.num.abs` remain for projects that
import them. `std.num.abs` refuses the minimum value with a precondition
instead. `std.num` also publishes the nullary constants `i64_min()` and
`i64_max()`, so argument count separates the two: without arguments these names
are ordinary declarations, and with arguments they are the compiler functions.

## Exact functions on `f64`

| Name | Persistent identity | Signature | Meaning |
| --- | --- | --- | --- |
| `f64_sqrt` | `core.num.f64_sqrt` | `(value: f64) -> f64` | Square root rounded to nearest, ties to even |
| `f64_floor` | `core.num.f64_floor` | `(value: f64) -> f64` | Largest integral value not above `value` |
| `f64_ceil` | `core.num.f64_ceil` | `(value: f64) -> f64` | Smallest integral value not below `value` |
| `f64_trunc` | `core.num.f64_trunc` | `(value: f64) -> f64` | Integral value toward zero |
| `f64_abs` | `core.num.f64_abs` | `(value: f64) -> f64` | `value` with its sign bit cleared |

These functions never fail. They are the operations IEEE-754 specifies
exactly, so every non-NaN result has the same bits on every backend. The
library results of functions such as `pow` and `exp` differ between platforms,
so those are [provided as source](#exponential-and-logarithm). There is no `sin`
or other trigonometric function.

- `f64_sqrt` of a value below zero, including negative infinity, is NaN.
  `f64_sqrt(-0.0)` is `-0.0`.
- Rounding keeps the sign of zero: `f64_ceil(-0.5)`, `f64_trunc(-0.5)` and
  every rounding of `-0.0` are `-0.0`. `f64_abs(-0.0)` is `0.0`.
- Infinities round to themselves. NaN gives NaN from every function. As in
  [Interpreter v1](INTERPRETER-V1.md), the sign and payload of a NaN are not
  pinned across backends.

`i64_from_f64(f64_floor(x))` gives an integer floor; the conversion still
fails with its own checked status outside the `i64` range.

## Provided functions

These are source that a file gets when it calls them, by the rule of
[split and lines](TEXT-TOOLKIT-V1.md#split-and-lines): `fmt` keeps the call and
leaves the function out, and every backend computes the same result.

| Function | Result |
| --- | --- |
| `i64_clamp(value, low, high)`, `f64_clamp(value, low, high)` | `value`, or the limit it is beyond; `low > high` is a contract failure |
| `f64_min(a, b)` | `b` when it is smaller, else `a` |
| `f64_max(a, b)` | `b` when it is larger, else `a` |
| `i64_pow(base, exponent: i64)` | The power; `x^0` is `1`, a negative exponent is a contract failure, and a result outside `i64` is the overflow of `*` |
| `i64_gcd(a, b)` | The greatest common divisor, never negative; `0` only for two zeros |
| `i64_lcm(a, b)` | The least common multiple, never negative; `0` when either is zero, and a result outside `i64` fails as `*` does |
| `f64_powi(base, exponent: i64)` | The power by repeated squaring, with the rounding of `*`; `1.0 / …` for a negative exponent |

Every comparison with NaN is false. So `f64_min(a, b)` and `f64_max(a, b)` give
`a` when either is NaN, and `f64_clamp` returns a NaN `value`. The two zeros are
equal, so `f64_min(0.0, -0.0)` is `0.0`. `f64_powi` rounds at each step and can
differ from an exactly rounded power in the last digits. `f64_pow` is closer.
The methods `a.gcd(b)` and `a.lcm(b)` are the same calls. `i64_gcd` of the smallest
`i64` and itself or zero is `2^63`, so it fails with the overflow status.

### Nonnegative least common multiple

The [std.num example](../std/num/src/examples.spx) imports `std.num.lcm_fits`
and `std.num.lcm`. Both require nonnegative `i64` operands, just like
`std.num.gcd`. When either operand is zero, including two zeros,
`lcm_fits` returns `true` and `lcm` returns zero.

For positive operands, divide one operand by the greatest common divisor.
The result fits exactly when this quotient is at most `i64_max()` divided
by the other operand. The fit check never forms a product. `lcm` requires
that check to pass before multiplying the reduced factor by the other
operand. For example, `lcm(i64_max(), 7)` returns `i64_max()` because 7
divides that number. The coprime pair 27 and 341606371735362067 has least
common multiple 9223372036854775809, so `lcm_fits` returns `false` and
`lcm` fails its precondition. The signed `i64_lcm` and `.lcm` operations
retain their arithmetic overflow behavior.

### Constants, roots and rounding

| Function | Method | Result |
| --- | --- | --- |
| `f64_pi()`, `f64_e()` | | The nearest `f64` to pi and to Euler's number |
| `f64_degrees(x)`, `f64_radians(x)` | `x.to_degrees()`, `x.to_radians()` | The angle `x` in radians as degrees, and the way back |
| `f64_hypot(x, y)` | `x.hypot(y)` | `sqrt(x^2 + y^2)` without overflow on the way |
| `f64_cbrt(x)` | `x.cbrt()` | The cube root, also of a negative `x` |
| `f64_round_to(x, decimals: i64)` | `x.round_to(decimals)` | `x` rounded to 0 to 22 decimals; another count is a contract failure |

- **Error bound:** 1 unit in the last place. The largest found is 0.501 for results
  above `1e-270`, and 0.81 for smaller ones, on 50,000 random arguments for each of
  nine ranges. The cubes of all whole numbers up to 20,000 have an exact root.
- **`f64_round_to`** decides by the exact value of `x`, as `string_format("{:.2}", x)`
  does and as Python's `round` does. An exact half goes to the even digit:
  `f64_round_to(0.125, 2)` is `0.12` and `f64_round_to(0.375, 2)` is `0.38`.
  `f64_round_to(2.675, 2)` is `2.67`, because the `f64` written `2.675` is a little
  less. The result is the nearest `f64` to the decimal number, so it may print more
  digits when it is added up; round again or print it with `{:.2}`.
- `f64_round_to(-0.0, 2)` is `-0.0`, and so is `f64_round_to(-0.004, 2)`.
- An infinity stays one, and NaN gives NaN, except that `f64_hypot` of an infinity
  and NaN is infinity, as in C.
- **Cost on the interpreter:** under 100 steps for the angles, 150 for
  `f64_round_to(x, 2)`, 300 for `f64_hypot` and 500 for `f64_cbrt`.

### Exponential and logarithm

| Function | Method | Result |
| --- | --- | --- |
| `f64_exp(x)` | `x.exp()` | `e^x`; infinity above about 709.78, zero below about -745.13 |
| `f64_ln(x)` | `x.ln()` | The natural logarithm; negative infinity for zero and NaN for a negative `x` |
| `f64_log10(x)`, `f64_log2(x)` | `x.log10()`, `x.log2()` | The logarithms to base 10 and 2, exact for a power of the base |
| `f64_pow(x, y)` | `x.powf(y)`, `x.pow(y)` | `x^y`, with the special cases of C: `x^0` and `1^y` are `1` also for NaN, and a negative `x` needs an integral `y`, else the result is NaN |

They never fail. They use only operations that IEEE-754 rounds exactly, so every
non-NaN result has the same bits on the interpreter, native C11 and Core Wasm.
[Same bits](#same-bits) names the limit of that promise for native code.

- **Error bound:** less than one unit in the last place, subnormal results
  included. The largest error found against 60-digit references on 100,000
  random arguments for each of nine ranges is 0.76 units for `f64_exp` and
  `f64_pow`, and 0.501 for the logarithms. About one result in eighty of `f64_exp` and
  `f64_pow` is not the nearest `f64`.
- A power whose exact value is an `f64` was exact in every tested case, such as
  `f64_pow(2.0, 10.0) == 1024.0` and `f64_pow(9.0, 0.5) == 3.0`.
- **Cost on the interpreter:** about 160 steps for `f64_exp`, 740 for a logarithm
  and 1,000 for `f64_pow`.
- The source also brings `f64_exp_sum`, `f64_log_scaled`, `f64_product_error` and
  `f64_sum_error`, which are not meant to be called by name. A file that declares
  one of these names itself and calls a function that needs it is
  [refused](TEXT-TOOLKIT-V1.md#split-and-lines).

### Angles

An angle is in radians: `f64_sin(f64_radians(90.0))` is `1.0`.

| Function | Method | Result | Error bound | Largest found |
| --- | --- | --- | --- | --- |
| `f64_sin(x)`, `f64_cos(x)` | `x.sin()`, `x.cos()` | Sine and cosine | 1 | 0.79 |
| `f64_tan(x)` | `x.tan()` | Tangent | 2 | 0.99 |
| `f64_asin(x)`, `f64_acos(x)` | `x.asin()`, `x.acos()` | Their inverses; NaN unless `x` is from -1 to 1 | 1 | 0.51 |
| `f64_atan(x)`, `f64_atan2(y, x)` | `x.atan()`, `y.atan2(x)` | The angle with tangent `x`; the angle of the point `(x, y)`, from `-pi` to `pi` | 1 | 0.51 |
| `f64_sinh(x)`, `f64_cosh(x)`, `f64_tanh(x)` | `x.sinh()`, `x.cosh()`, `x.tanh()` | The hyperbolic functions | 2.5 | 1.90 |

The errors are in units in the last place. The largest found are from 100,000
random arguments for each of 40 ranges, against references with at least 60
digits; subnormal numbers and arguments next to multiples of `pi / 2` are among
them.

They never fail. The special cases, such as `f64_atan2(0.0, -0.0)`, are those of
C, and the sine, cosine and tangent of an infinity are NaN. The [bits](#same-bits)
are the same on every engine.

- **Large angles** keep the bound, up to the largest `f64`: `f64_sin(1.0e22)` is
  `-0.8522008497671888`. The functions reduce the argument with as many digits of
  `2 / pi` as it needs. The `f64` itself may stand for a wide range of angles, which
  no function can repair.
- `f64_sin(f64_pi())` is `1.2246467991473532e-16`, the right value for that
  argument, which is not exactly `pi`.
- **Cost on the interpreter:** about 155 steps for a sine up to `pi / 4`, 235 up to
  a million and 900 to 1,450 above; 470 for `f64_atan2`, 640 for `f64_asin`; 60 to
  390 for the hyperbolic functions.
- The source also brings `f64_circle_part`, `f64_two_over_pi_digit`,
  `f64_angle_of_legs`, `f64_other_leg`, `f64_eighth_angle` and their `_low` parts,
  which are not meant to be called by name.

#### Measuring angle reduction

After reducing the angle to a quarter turn and a remainder, sine and cosine
evaluate only the polynomial needed in that quadrant. Tangent still uses both
polynomials and their compensation terms. The extra selection costs interpreter
steps for tangent. For example, a call through a one-argument wrapper gave the
following counts in [the focused replay](../scripts/opt3530.py) for #3530.
Each pair shows the count at `4d0a2360d` followed by the count at `fd2b565af`.

| Input | Sine | Cosine | Tangent |
| --- | ---: | ---: | ---: |
| 0.5 | 184 → 153 | 189 → 164 | 273 → 288 |
| 1.0 | 250 → 225 | 253 → 222 | 341 → 356 |
| 3.0 | 254 → 223 | 259 → 234 | 342 → 357 |
| 4.5 | 254 → 229 | 258 → 227 | 344 → 359 |
| 1000000.0 | 253 → 230 | 258 → 241 | 342 → 365 |
| 1.0e22 | 958 → 941 | 962 → 939 | 1048 → 1071 |

All 18 interpreter results matched bit for bit. The native replay on macOS
arm64 starts at `x = 1.0` and repeats `x = f(x) * 0.5 + 0.3` one million
times. After one warmup per executable, ten alternating pairs gave median
nanoseconds per turn of 27.36 → 26.68 for sine, 26.95 → 26.89 for cosine,
and 53.93 → 54.45 for tangent. This includes process launch and printing the
final value, which matched for each pair. The timings overlap. They establish
neither a general native speedup nor a ranking against another language.

### Statistics of a vector

| Function | Method | Result |
| --- | --- | --- |
| `vec_mean_f64(v)` | `v.mean()` | The arithmetic mean |
| `vec_median_f64(v)` | `v.median()` | The middle element in order, or halfway between the two middle ones; the same as `vec_quantile_f64(v, 0.5)` |
| `vec_quantile_f64(v, share)` | `v.quantile(share)` | The value below which `share` of the elements lie; `0.0` is the smallest element and `1.0` the largest |
| `vec_variance_f64(v)` | `v.variance()` | The variance of a sample: the squared distances from the mean, divided by `n - 1` |
| `vec_stddev_f64(v)` | `v.stddev()` | Its square root |
| `vec_min_f64(v)`, `vec_max_f64(v)`, `vec_min_i64(v)`, `vec_max_i64(v)` | `v.min()`, `v.max()` | The smallest and the largest element |

All of them borrow the vector and leave its order alone. For the variance of a
whole population, multiply by `(n - 1) / n`.

- **Refused by contract** (`semaprax.contract.v1` code 1): an empty vector, fewer
  than two elements for the variance and the standard deviation, and a `share`
  below 0, above 1 or NaN.
- **NaN:** one NaN among the elements makes every result NaN.
- **Order of the sum:** from the first element to the last, with compensated
  summation: what each `+` loses is added up beside the sum and joined at the end.
  A plain sum loses more the longer the vector is. For 8,000 numbers from 0 to 100
  its mean was up to 39 units in the last place off, and this one is the nearest
  `f64`. The sum of ten times `0.1` is `1.0` here. `vec_sum_f64` stays a plain sum,
  so `v.sum() / n` may differ from `v.mean()` in the last bits.
- **Interpolation:** the place is `share * (n - 1)` in the sorted elements, counted
  from 0 and rounded once. A whole place is that element. Otherwise, with `w` the
  fraction of the place, the result is `low * (1.0 - w) + high * w` of the two
  neighbours, never outside them. This is the default rule of NumPy and R (type 7);
  the last bits may differ from theirs.
- **Infinity:** a sum or a sum of squares beyond `f64` gives infinity, also when
  the exact mean would fit. The median and the quantiles do not overflow. An
  infinite element makes the variance NaN, and so do two infinities of different
  sign the mean and a place between them.

| Result | Error bound in units in the last place | Largest found |
| --- | --- | --- |
| mean | about 0.5; if the elements nearly cancel, up to `n² / 2^106` of their average size more | 0.5 |
| median | 0.5 (normal range) | 0.5 |
| quantile | 3 of the larger neighbour, for the place as rounded | 1.4 |
| variance | 6 | 3.0 |
| standard deviation | 4 | 1.8 |

The bounds hold where no square is subnormal, so for distances above about
`1e-145`. The largest errors are against exact rational arithmetic on 28,000
random vectors of 2 to 300 elements in seven families, wide, narrow and
cancelling ones among them. Equal elements give exactly that element as mean and
a variance of zero.

**Cost on the interpreter:** about 37 steps for each element for the mean, 29 for
the median, a quantile, the minimum and the maximum, and 79 for the variance.

### Same bits

Native code gives the bits of the other engines when the compiler builds it: it
calls `clang -std=c11` and writes one operation in each C statement, which keeps a
product and a sum from being joined into one step. Compiling the emitted C
yourself with other flags or another compiler, such as `-ffast-math` or
`-ffp-contract=fast`, may change the last bits.

## Shared rules

All operands and results are Copy scalars. Operands evaluate once, left to
right. Calls are admitted wherever a scalar conversion such as `u8_from_i64`
is: expressions, contracts, `while` conditions and loop bodies. The functions
allocate nothing, touch no String value and need no capability or host import.

Each name is reserved (`SPX-S113`), except that a function without parameters
may be called `i64_min` or `i64_max`. Source verification checks arity
(`SPX-T204`) and operand types (`SPX-T205`) and refuses explicit type
arguments (`SPX-T225`). A call is an ordinary monomorphic Call that carries
the persistent identity above in the semantic graph and the cache; HIR
validation checks its types independently. No graph, cache, prelude or status
schema changes, and programs that name none of these functions keep their
exact generated bytes.

## Backend lowering

| Backend | Logic | Shifts | Ordering and magnitude | `f64` functions |
| --- | --- | --- | --- | --- |
| Interpreter | Rust integer operators | Rust shifts after the count check | `min`, `max`, `checked_abs` | Rust `f64` methods |
| Native C11 | C bitwise operators | `uint64_t` shifts after the count check; the arithmetic shift complements a negative value around a logical shift | Conditional expressions; the checked negation helper for a negative magnitude | Private helpers on the IEEE-754 encoding |
| Core Wasm | `i64.and`, `i64.or`, `i64.xor` | `i64.shl`, `i64.shr_s`, `i64.shr_u` after an unsigned count comparison | `i64.lt_s` or `i64.gt_s` with `select`; a shift and subtraction after the minimum-value check | `f64.sqrt`, `f64.floor`, `f64.ceil`, `f64.trunc`, `f64.abs` |

A failed shift uses the additive Wasm conversion wire status 21, as the
checked integer conversions do.

Generated C still links without `libm`. `spx_f64_sqrt` uses the `sqrtsd` or
`fsqrt` instruction on SSE2 and AArch64, and an integer algorithm with the
same rounding elsewhere or when `SPX_F64_SQRT_PORTABLE` is defined. The
helpers appear only in programs that call an `f64` function above.

## Focused executable gates

- `--test language integer_profiles::bitwise`: one source on the interpreter,
  C11 O0/O2 and scalar plus aggregate Core Wasm. It covers `i64` extremes,
  counts 0, 63, 64, -1 and `i64::MIN`, a CRC-32 loop, contracts, lazy
  evaluation, failure order, a live owner across a failed shift, and the
  source diagnostics.
- `--test language integer_profiles::bit_operators`: the operators on the same
  backends: precedence, neighbouring tokens, compound assignment, contracts,
  count failures and failure order. It also covers equal graphs after `fmt` and
  every refusal above.
- `--test language integer_profiles::float_functions`: the same backends over
  halves, signed zeros, infinities, NaN, negative roots, a loop and a
  contract. It also compares both C square roots and the other helpers bit
  for bit with Rust on about 3,000 values, subnormals included.
- `--test language integer_profiles::ordering`: the same backends over equal,
  mixed-sign and extreme operands, nested calls, a loop, contracts, the
  minimum-value failure, failure order and a live owner, plus the nullary names.
- `--lib hir::validation::string_intrinsic::tests`: reserved identities. This
  gate is authored but has not run on the current head.
