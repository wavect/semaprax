//! `f64_min`, `f64_max`, `i64_clamp`, `f64_clamp`, `i64_pow`, `f64_powi`,
//! `i64_gcd` and `i64_lcm`, provided functions of `split` (`docs/NUMERIC-FUNCTIONS-V1.md`). `i64_min`,
//! `i64_max`, `i64_abs` and `f64_abs` are compiler-owned.

use super::split::Function;

/// `a` unless `b` is smaller, so a NaN in `b` is passed over and one in `a` kept.
const MIN_SOURCE: &str = r#"
@id("MODULE.f64_min")
fn f64_min(a: f64, b: f64) -> f64
{
    if b < a { b } else { a }
}
"#;

/// `a` unless `b` is larger.
const MAX_SOURCE: &str = r#"
@id("MODULE.f64_max")
fn f64_max(a: f64, b: f64) -> f64
{
    if b > a { b } else { a }
}
"#;

/// `value`, or the limit it is beyond.
const CLAMP_I64_SOURCE: &str = r#"
@id("MODULE.i64_clamp")
fn i64_clamp(value: i64, low: i64, high: i64) -> i64
    requires low <= high
{
    if value < low { low } else if value > high { high } else { value }
}
"#;

/// The same for `f64`; a NaN `value` is returned as it is.
const CLAMP_F64_SOURCE: &str = r#"
@id("MODULE.f64_clamp")
fn f64_clamp(value: f64, low: f64, high: f64) -> f64
    requires low <= high
{
    if value < low { low } else if value > high { high } else { value }
}
"#;

/// By squaring: at most 63 rounds. A square is taken only where a later factor
/// needs it, so only a result outside `i64` overflows.
const POW_SOURCE: &str = r#"
@id("MODULE.i64_pow")
fn i64_pow(base: i64, exponent: i64) -> i64
    requires exponent >= 0
{
    let mut product = 1;
    let mut square = base;
    let mut left = exponent;
    while left > 0 {
        if left % 2 == 1 {
            product = product * square;
        }
        left = left / 2;
        if left > 0 {
            square = square * square;
        }
    }
    product
}
"#;

/// By squaring, with the rounding of `*`; `1.0 / …` for a negative exponent.
const POWI_SOURCE: &str = r#"
@id("MODULE.f64_powi")
fn f64_powi(base: f64, exponent: i64) -> f64
{
    let mut product = 1.0;
    let mut square = base;
    let mut left = exponent;
    while left != 0 {
        if left % 2 != 0 {
            product = product * square;
        }
        square = square * square;
        left = left / 2;
    }
    if exponent < 0 { 1.0 / product } else { product }
}
"#;

/// Zero only for two zeros.
const GCD_SOURCE: &str = r#"
@id("MODULE.i64_gcd")
fn i64_gcd(a: i64, b: i64) -> i64
{
    i64_gcd_part(a, b)
}
"#;

/// The quotient is exact, so only a result outside `i64` overflows.
const LCM_SOURCE: &str = r#"
@id("MODULE.i64_lcm")
fn i64_lcm(a: i64, b: i64) -> i64
{
    if a == 0 || b == 0 {
        return 0;
    }
    i64_abs(a / i64_gcd_part(a, b) * b)
}
"#;

/// Euclid over numbers that are not positive, which hold every `i64`. Only
/// `2^63` overflows, the divisor of the smallest `i64` and itself or zero.
const GCD_PART_SOURCE: &str = r#"
@id("MODULE.i64_gcd_part")
fn i64_gcd_part(a: i64, b: i64) -> i64
{
    let mut left = if a > 0 { -a } else { a };
    let mut right = if b > 0 { -b } else { b };
    while right != 0 {
        if right == -1 {
            return 1;
        }
        let rest = left % right;
        left = right;
        right = rest;
    }
    -left
}
"#;

/// Name, the method that `method_calls` reads for it, and source.
pub(super) const FUNCTIONS: [Function; 9] = [
    ("f64_min", "min", MIN_SOURCE),
    ("f64_max", "max", MAX_SOURCE),
    ("i64_clamp", "clamp", CLAMP_I64_SOURCE),
    ("f64_clamp", "clamp", CLAMP_F64_SOURCE),
    ("i64_pow", "pow", POW_SOURCE),
    ("f64_powi", "powi", POWI_SOURCE),
    ("i64_gcd", "gcd", GCD_SOURCE),
    ("i64_lcm", "lcm", LCM_SOURCE),
    ("i64_gcd_part", "", GCD_PART_SOURCE),
];
