//! `f64_pi`, `f64_e`, `f64_degrees`, `f64_radians`, `f64_hypot`, `f64_cbrt` and
//! `f64_round_to`, provided functions of `split`
//! (`docs/NUMERIC-FUNCTIONS-V1.md`, constants, roots and rounding).
//!
//! As in `transcendental`, only operations that IEEE-754 rounds exactly, so
//! every engine computes the same bits.

use super::split::Function;

/// The nearest `f64` to pi. The language has no named constants, so it is a
/// function without parameters, as `i64_max()` of `std.num` is.
const PI_SOURCE: &str = r#"
@id("MODULE.f64_pi")
fn f64_pi() -> f64
{
    3.141592653589793
}
"#;

/// The nearest `f64` to Euler's number.
const E_SOURCE: &str = r#"
@id("MODULE.f64_e")
fn f64_e() -> f64
{
    2.718281828459045
}
"#;

/// The factor in two parts, so that the product is rounded once. Beyond `1e290`
/// and below `1e-270` the error of a product has no exact `f64`.
const DEGREES_SOURCE: &str = r#"
@id("MODULE.f64_degrees")
fn f64_degrees(value: f64) -> f64
{
    let product = value * 57.29577951308232;
    if !(f64_abs(product) <= 1.0e290) || f64_abs(product) < 1.0e-270 {
        return product;
    }
    product + (f64_product_error(value, 57.29577951308232) + value * -1.9878495670576283e-15)
}
"#;

const RADIANS_SOURCE: &str = r#"
@id("MODULE.f64_radians")
fn f64_radians(value: f64) -> f64
{
    let product = value * 0.017453292519943295;
    if !(f64_abs(product) <= 1.0e290) || f64_abs(product) < 1.0e-270 {
        return product;
    }
    product + (f64_product_error(value, 0.017453292519943295) + value * 2.9486522708701687e-19)
}
"#;

/// The root of the exact sum of both squares, with one step of Newton. Powers of
/// two keep the squares in range. Below `2^-28` the square of the shorter side
/// only adds its first term.
const HYPOT_SOURCE: &str = r#"
@id("MODULE.f64_hypot")
fn f64_hypot(x: f64, y: f64) -> f64
{
    let a = f64_abs(x);
    let b = f64_abs(y);
    if a > 1.7976931348623157e308 || b > 1.7976931348623157e308 {
        return 1.0 / 0.0;
    }
    if a != a || b != b {
        return a + b;
    }
    if a == 0.0 || b == 0.0 {
        return a + b;
    }
    let mut long = if a < b { b } else { a };
    let mut short = if a < b { a } else { b };
    if short <= long * 3.725290298461914e-9 {
        return long + short * (0.5 * (short / long));
    }
    let mut scale = 1.0;
    if long > 1.0e150 {
        scale = 4.149515568880993e180;
        long = long * 2.409919865102884e-181;
        short = short * 2.409919865102884e-181;
    } else if long < 1.0e-100 {
        scale = 2.409919865102884e-181;
        long = long * 4.149515568880993e180;
        short = short * 4.149515568880993e180;
    }
    let square = long * long;
    let other = short * short;
    let sum = square + other;
    let sum_low = f64_sum_error(square, other) + (f64_product_error(long, long) + f64_product_error(short, short));
    let root = f64_sqrt(sum);
    let left = (sum - root * root) - f64_product_error(root, root);
    (root + (left + sum_low) / (2.0 * root)) * scale
}
"#;

/// `m` is brought between 1 and 8 by powers of eight. Four steps of Newton give
/// the root to the last place, and the last one uses the exact cube.
const CBRT_SOURCE: &str = r#"
@id("MODULE.f64_cbrt")
fn f64_cbrt(value: f64) -> f64
{
    let mut m = f64_abs(value);
    if value == 0.0 || !(m <= 1.7976931348623157e308) {
        return value;
    }
    let mut root = 1.0;
    while m < 1.0 {
        m = m * 2.037035976334486e90;
        root = root * 7.888609052210118e-31;
    }
    let mut cube = 1.552518092300709e231;
    let mut part = 1.157920892373162e77;
    while part >= 2.0 {
        if m >= cube {
            m = m / cube;
            root = root * part;
        }
        cube = f64_sqrt(cube);
        part = f64_sqrt(part);
    }
    let mut y = 0.93 + 0.145 * m;
    let mut rounds = 0;
    while rounds < 4 {
        y = y - (y - m / (y * y)) / 3.0;
        rounds = rounds + 1;
    }
    let square = y * y;
    let cubed = square * y;
    let left = ((m - cubed) - f64_product_error(square, y)) - f64_product_error(y, y) * y;
    let found = (y + left / (3.0 * square)) * root;
    if value < 0.0 { -found } else { found }
}
"#;

/// Both sides of the quotient are exact, so it is the nearest `f64` to the
/// decimal number. From `2^53` on, `value` has no digit behind the last one. A
/// zero keeps its sign, as a negative value that rounds to zero does.
const ROUND_TO_SOURCE: &str = r#"
@id("MODULE.f64_round_to")
fn f64_round_to(value: f64, decimals: i64) -> f64
    requires decimals >= 0 && decimals <= 22
{
    let mut power = 1.0;
    let mut left = decimals;
    while left > 0 {
        power = power * 10.0;
        left = left - 1;
    }
    let size = f64_abs(value);
    let scaled = size * power;
    if !(scaled < 9007199254740992.0) || value == 0.0 {
        return value;
    }
    let whole = f64_scaled_round(size, power);
    if value < 0.0 { -(whole / power) } else { whole / power }
}
"#;

/// The one rounding rule of decimals: the integer nearest to the exact product
/// of `size` and `power`, both positive and the product below `2^53`, and of two
/// as near the even one, as in Python, C, Rust and Go. It has `f64_round_to` and
/// the text of an `f64` (`decimals`). A product that is not half way between two
/// integers after rounding was on the same side before, so only the others ask
/// what the rounding lost. From `2^52` on the product itself went to the even
/// integer when it was half way.
const SCALED_ROUND_SOURCE: &str = r#"
@id("MODULE.f64_scaled_round")
fn f64_scaled_round(size: f64, power: f64) -> f64
{
    let scaled = size * power;
    let below = f64_floor(scaled);
    let part = scaled - below;
    if part < 0.5 && scaled < 4503599627370496.0 {
        below
    } else {
        let lost = if part > 0.5 { 0.0 } else { f64_product_error(size, power) };
        let over = part - 0.5 + lost;
        if over > 0.0 || over == 0.0 && f64_floor(below * 0.5) * 2.0 != below { below + 1.0 } else { below }
    }
}
"#;

/// Name, the method that `method_calls` reads for it, and source. The last one
/// has no method: others call it. What it calls is in `transcendental`.
pub(super) const FUNCTIONS: [Function; 8] = [
    ("f64_pi", "", PI_SOURCE),
    ("f64_e", "", E_SOURCE),
    ("f64_degrees", "to_degrees", DEGREES_SOURCE),
    ("f64_radians", "to_radians", RADIANS_SOURCE),
    ("f64_hypot", "hypot", HYPOT_SOURCE),
    ("f64_cbrt", "cbrt", CBRT_SOURCE),
    ("f64_round_to", "round_to", ROUND_TO_SOURCE),
    ("f64_scaled_round", "", SCALED_ROUND_SOURCE),
];
