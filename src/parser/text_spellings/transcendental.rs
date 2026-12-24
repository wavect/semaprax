//! `f64_exp`, `f64_ln`, `f64_log10`, `f64_log2` and `f64_pow`, provided
//! functions of `split` (`docs/NUMERIC-FUNCTIONS-V1.md`, exponential and
//! logarithm).
//!
//! The library functions of the platforms differ in the last bits. These use
//! only `+`, `-`, `*`, `/`, comparisons and functions of `f64` that IEEE-754
//! rounds exactly, so every engine computes the same bits. Native C has one
//! operation for each statement, and `clang -std=c11` joins a product and a sum
//! only inside one expression.
//!
//! `f64_product_error(a, b)` and `f64_sum_error(a, b)` give what the rounding
//! of `a * b` and `a + b` lost (Dekker, Knuth). With them the logarithm is a
//! sum of two `f64`: `m = x / 2^k` lies between `sqrt(1/2)` and `sqrt(2)`,
//! `f = (m - 1) / (m + 1)`, and
//!
//! ```text
//! ln x = k ln 2 + 2 f + 2 f s (1/3 + s (1/5 + s (1/7 + … + s^9/25)))   s = f f
//! ```
//!
//! where everything up to `1/5` is kept in two parts and the omitted terms are
//! below `2^-70` of the result. `f64_ln` rounds that sum once. `f64_pow` gives
//! both parts, times the exponent, to the exponential. `f64_exp_sum(v, low)`
//! is `exp(v + low)`: `v = k ln 2 + r` with `|r| <= ln(2) / 2`, the Taylor
//! polynomial of degree 14, and one exact power of two at the end.
//!
//! The errors are below one unit in the last place. The largest that a model
//! of the same operations showed against 60 digits is 0.76 for `f64_exp` and
//! `f64_pow` and 0.501 for `f64_ln`.

use super::split::Function;

/// From `m` to `second + rest`, the logarithm in two parts.
macro_rules! logarithm {
    () => {
        r#"    let mut twos = 0.0;
    if m < 2.2250738585072014e-308 {
        m = m * 18014398509481984.0;
        twos = -54.0;
    }
    let mut step = 512.0;
    let mut scale = 1.3407807929942597e154;
    while step >= 1.0 {
        if m >= scale {
            m = m / scale;
            twos = twos + step;
        } else if m * scale < 1.0 {
            m = m * scale;
            twos = twos - step;
        }
        scale = f64_sqrt(scale);
        step = step * 0.5;
    }
    if m > 1.4142135623730951 {
        m = m * 0.5;
        twos = twos + 1.0;
    } else if m < 0.7071067811865476 {
        m = m * 2.0;
        twos = twos - 1.0;
    }
    let den = m + 1.0;
    let f = (m - 1.0) / den;
    let f_low = (((m - 1.0) - f * den) - f64_product_error(f, den) - f * f64_sum_error(m, 1.0)) / den;
    let s = f * f;
    let s_low = f64_product_error(f, f) + 2.0 * f * f_low;
    let q = s * (0.14285714285714285 + s * (0.1111111111111111 + s * (0.09090909090909091 + s * (0.07692307692307693 + s * (0.06666666666666667 + s * (0.058823529411764705 + s * (0.05263157894736842 + s * (0.047619047619047616 + s * (0.043478260869565216 + s * (0.04))))))))));
    let a = 0.2 + q;
    let a_low = ((0.2 - a) + q) + -1.1102230246251566e-17;
    let b = s * a;
    let b_low = f64_product_error(s, a) + (s * a_low + s_low * a);
    let c = 0.3333333333333333 + b;
    let c_low = ((0.3333333333333333 - c) + b) + (1.850371707708594e-17 + b_low);
    let d = s * c;
    let d_low = f64_product_error(s, c) + (s * c_low + s_low * c);
    let e = f * d;
    let e_low = f64_product_error(f, d) + (f * d_low + f_low * d);
    let whole = twos * 0.6931471803691238;
    let first = whole + 2.0 * f;
    let second = first + 2.0 * e;
    let rest = (f64_sum_error(whole, 2.0 * f) + f64_sum_error(first, 2.0 * e))
        + (twos * 1.9082149292705877e-10 + 2.0 * (f_low + e_low));
"#
    };
}

const LN_SOURCE: &str = concat!(
    r#"
@id("MODULE.f64_ln")
fn f64_ln(value: f64) -> f64
{
    if value < 0.0 {
        return 0.0 / 0.0;
    }
    if value == 0.0 {
        return -1.0 / 0.0;
    }
    if !(value <= 1.7976931348623157e308) {
        return value;
    }
    let mut m = value;
"#,
    logarithm!(),
    r#"    second + rest
}
"#
);

const LOG10_SOURCE: &str = r#"
@id("MODULE.f64_log10")
fn f64_log10(value: f64) -> f64
{
    f64_log_scaled(value, 0.4342944819032518, 1.098319650216765e-17)
}
"#;

const LOG2_SOURCE: &str = r#"
@id("MODULE.f64_log2")
fn f64_log2(value: f64) -> f64
{
    f64_log_scaled(value, 1.4426950408889634, 2.0355273740931033e-17)
}
"#;

/// The logarithm times a factor in two parts, rounded once, so a power of the
/// base gives its exact exponent.
const LOG_SCALED_SOURCE: &str = concat!(
    r#"
@id("MODULE.f64_log_scaled")
fn f64_log_scaled(value: f64, factor: f64, factor_low: f64) -> f64
{
    if value < 0.0 {
        return 0.0 / 0.0;
    }
    if value == 0.0 {
        return -1.0 / 0.0;
    }
    if !(value <= 1.7976931348623157e308) {
        return value;
    }
    let mut m = value;
"#,
    logarithm!(),
    r#"    let ln = second + rest;
    let ln_low = (second - ln) + rest;
    ln * factor + (f64_product_error(ln, factor) + (ln * factor_low + ln_low * factor))
}
"#
);

/// The special cases are those of C and of Rust's `powf`.
const POW_SOURCE: &str = concat!(
    r#"
@id("MODULE.f64_pow")
fn f64_pow(base: f64, exponent: f64) -> f64
{
    if exponent == 0.0 || base == 1.0 {
        return 1.0;
    }
    if base != base || exponent != exponent {
        return base + exponent;
    }
    let size = f64_abs(base);
    if f64_abs(exponent) > 1.7976931348623157e308 {
        if size == 1.0 {
            return 1.0;
        }
        return if (size > 1.0) == (exponent > 0.0) { 1.0 / 0.0 } else { 0.0 };
    }
    let integral = f64_trunc(exponent) == exponent;
    let odd = integral && f64_trunc(exponent * 0.5) * 2.0 != exponent;
    let sign = if odd && (base < 0.0 || 1.0 / base < 0.0) { -1.0 } else { 1.0 };
    if size == 0.0 || size > 1.7976931348623157e308 {
        return if (size == 0.0) == (exponent < 0.0) { sign / 0.0 } else { sign * 0.0 };
    }
    if base < 0.0 && !integral {
        return 0.0 / 0.0;
    }
    let mut m = size;
"#,
    logarithm!(),
    r#"    let ln = second + rest;
    let ln_low = (second - ln) + rest;
    let product = exponent * ln;
    if f64_abs(product) > 1100.0 {
        return sign * f64_exp_sum(product, 0.0);
    }
    sign * f64_exp_sum(product, f64_product_error(exponent, ln) + exponent * ln_low)
}
"#
);

const EXP_SOURCE: &str = r#"
@id("MODULE.f64_exp")
fn f64_exp(value: f64) -> f64
{
    f64_exp_sum(value, 0.0)
}
"#;

/// `exp(value + low)` for a `low` far below the last place of `value`. The
/// powers of two are taken so that only the last product can be subnormal.
const EXP_SUM_SOURCE: &str = r#"
@id("MODULE.f64_exp_sum")
fn f64_exp_sum(value: f64, low: f64) -> f64
{
    if value != value {
        return value;
    }
    if value > 710.0 {
        return 1.0 / 0.0;
    }
    if value < -746.0 {
        return 0.0;
    }
    let mut twos = f64_floor(value * 1.4426950408889634 + 0.5);
    let near = value - twos * 0.6931471803691238;
    let rest = low - twos * 1.9082149292705877e-10;
    let r = near + rest;
    let tail = (near - r) + rest;
    let series = 0.5 + r * (0.16666666666666666 + r * (0.041666666666666664 + r * (0.008333333333333333 + r * (0.001388888888888889 + r * (0.0001984126984126984 + r * (2.48015873015873e-05 + r * (2.7557319223985893e-06 + r * (2.755731922398589e-07 + r * (2.505210838544172e-08 + r * (2.08767569878681e-09 + r * (1.6059043836821613e-10 + r * (1.1470745597729725e-11))))))))))));
    let curve = r * r * series;
    let line = 1.0 + r;
    let mut power = line + (f64_sum_error(1.0, r) + (curve + tail * (line + curve)));
    while twos >= 60.0 {
        power = power * 1152921504606846976.0;
        twos = twos - 60.0;
    }
    while twos <= -60.0 {
        power = power / 1152921504606846976.0;
        twos = twos + 60.0;
    }
    if twos < 0.0 {
        return power / f64_from_i64(i64_shl(1, i64_from_f64(-twos)));
    }
    power * f64_from_i64(i64_shl(1, i64_from_f64(twos)))
}
"#;

const PRODUCT_ERROR_SOURCE: &str = r#"
@id("MODULE.f64_product_error")
fn f64_product_error(a: f64, b: f64) -> f64
{
    let wide_a = 134217729.0 * a;
    let high_a = wide_a - (wide_a - a);
    let low_a = a - high_a;
    let wide_b = 134217729.0 * b;
    let high_b = wide_b - (wide_b - b);
    let low_b = b - high_b;
    let product = a * b;
    ((high_a * high_b - product) + high_a * low_b + low_a * high_b) + low_a * low_b
}
"#;

const SUM_ERROR_SOURCE: &str = r#"
@id("MODULE.f64_sum_error")
fn f64_sum_error(a: f64, b: f64) -> f64
{
    let sum = a + b;
    let part = sum - a;
    (a - (sum - part)) + (b - part)
}
"#;

/// Name, the method that `method_calls` reads for it, and source. A function
/// stands before those that it calls, which its own text then brings in.
pub(super) const FUNCTIONS: [Function; 9] = [
    ("f64_pow", "powf|pow", POW_SOURCE),
    ("f64_ln", "ln", LN_SOURCE),
    ("f64_log10", "log10", LOG10_SOURCE),
    ("f64_log2", "log2", LOG2_SOURCE),
    ("f64_log_scaled", "", LOG_SCALED_SOURCE),
    ("f64_exp", "exp", EXP_SOURCE),
    ("f64_exp_sum", "", EXP_SUM_SOURCE),
    ("f64_product_error", "", PRODUCT_ERROR_SOURCE),
    ("f64_sum_error", "", SUM_ERROR_SOURCE),
];
