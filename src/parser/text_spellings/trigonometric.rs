//! `f64_sin`, `f64_cos`, `f64_tan`, `f64_asin`, `f64_acos`, `f64_atan`,
//! `f64_atan2`, `f64_sinh`, `f64_cosh` and `f64_tanh`, provided functions of
//! `split` (`docs/NUMERIC-FUNCTIONS-V1.md`, angles).
//!
//! As in `transcendental`, only operations that IEEE-754 rounds exactly, so
//! every engine computes the same bits. Values that the last rounding needs are
//! kept in two parts, and the series are those of Taylor. A sine is as accurate
//! for `1e300` as for `1`: the argument is reduced with as many digits of
//! `2 / pi` as it needs.

use super::split::Function;

const SIN_SOURCE: &str = r#"
@id("MODULE.f64_sin")
fn f64_sin(value: f64) -> f64
{
    f64_circle_part(value, 0)
}
"#;

const COS_SOURCE: &str = r#"
@id("MODULE.f64_cos")
fn f64_cos(value: f64) -> f64
{
    f64_circle_part(value, 1)
}
"#;

const TAN_SOURCE: &str = r#"
@id("MODULE.f64_tan")
fn f64_tan(value: f64) -> f64
{
    f64_circle_part(value, 2)
}
"#;

/// The sine (`part` 0), cosine (1) or tangent (2). `size` is `turns` quarter
/// turns and `high + low`. Up to a million the quarter turn is taken off in four
/// pieces, of which 33 bits each times `turns` are exact. Above, `size` is four
/// digits `a` to `d` to the base `2^24`, and only the digits of `2 / pi` that
/// matter modulo four turns are multiplied: seven places behind the point.
/// Odd quadrants swap the reduced sine and cosine. Skip only the polynomial
/// for the opposite part so tangent retains both compensated remainders.
const CIRCLE_PART_SOURCE: &str = r#"
@id("MODULE.f64_circle_part")
fn f64_circle_part(value: f64, part: i64) -> f64
{
    if !(f64_abs(value) <= 1.7976931348623157e308) {
        return value - value;
    }
    if value == 0.0 {
        return if part == 1 { 1.0 } else { value };
    }
    let size = f64_abs(value);
    let mut turns = 0.0;
    let mut high = size;
    let mut low = 0.0;
    if size > 1.0e6 {
        let mut power = 0;
        let mut top = size;
        while top >= 16777216.0 {
            top = top / 16777216.0;
            power = power + 1;
        }
        let a = f64_floor(top);
        top = (top - a) * 16777216.0;
        let b = f64_floor(top);
        top = (top - b) * 16777216.0;
        let c = f64_floor(top);
        let d = (top - c) * 16777216.0;
        let mut at = power + 7;
        let mut e = f64_two_over_pi_digit(at);
        let mut f = f64_two_over_pi_digit(at - 1);
        let mut g = f64_two_over_pi_digit(at - 2);
        let mut h = f64_two_over_pi_digit(at - 3);
        let mut unit = 2.6727647100921956e-51;
        high = 0.0;
        while at > power {
            let whole = a * e + b * f + c * g + d * h + turns;
            turns = f64_floor(whole / 16777216.0);
            let mut digit = whole - turns * 16777216.0;
            at = at - 1;
            if at == power && digit >= 8388608.0 {
                digit = digit - 16777216.0;
                turns = turns + 1.0;
            }
            digit = digit * unit;
            unit = unit * 16777216.0;
            low = low + f64_sum_error(high, digit);
            high = high + digit;
            e = f;
            f = g;
            g = h;
            h = f64_two_over_pi_digit(at - 3);
        }
        turns = a * e + b * f + c * g + d * h + turns;
        let share = high + low;
        let share_low = (high - share) + low;
        high = share * 1.5707963267948966;
        low = f64_product_error(share, 1.5707963267948966) + (share * 6.123233995736766e-17 + share_low * 1.5707963267948966);
    } else if size > 0.7853981633974483 {
        turns = f64_floor(size * 0.6366197723675814 + 0.5);
        let first = size - turns * 1.5707963267341256;
        let two = -(turns * 6.077100506303966e-11);
        let three = -(turns * 2.0222662487111665e-21);
        let second = first + two;
        high = second + three;
        low = (f64_sum_error(first, two) + f64_sum_error(second, three)) - turns * 8.4784276603689e-32;
    }
    let near = high + low;
    let rest = (high - near) + low;
    let s = near * near;
    let half = 0.5 * s;
    let line = 1.0 - half;
    let quarter = if turns < 4.0 { turns } else { turns - f64_floor(turns * 0.25) * 4.0 };
    let odd = quarter == 1.0 || quarter == 3.0;
    let sine_part = if odd { 1 } else { 0 };
    let cosine_part = if odd { 0 } else { 1 };
    let sine_rest = if part == cosine_part {
        0.0
    } else {
        near * s * (-0.16666666666666666 + s * (0.008333333333333333 + s * (-0.0001984126984126984 + s * (2.7557319223985893e-6 + s * (-2.505210838544172e-8 + s * (1.6059043836821613e-10 + s * (-7.647163731819816e-13 + s * (2.8114572543455206e-15)))))))) + rest * line
    };
    let cosine_rest = if part == sine_part {
        0.0
    } else {
        ((1.0 - line) - half) + (s * s * (0.041666666666666664 + s * (-0.001388888888888889 + s * (2.48015873015873e-5 + s * (-2.755731922398589e-7 + s * (2.08767569878681e-9 + s * (-1.1470745597729725e-11 + s * (4.779477332387385e-14 + s * (-1.5619206968586225e-16)))))))) - near * rest)
    };
    let sine = near + sine_rest;
    let cosine = line + cosine_rest;
    if part == 0 {
        let found = if odd { cosine } else { sine };
        return if (quarter >= 2.0) == (value < 0.0) { found } else { -found };
    }
    if part == 1 {
        let found = if odd { sine } else { cosine };
        return if quarter == 1.0 || quarter == 2.0 { -found } else { found };
    }
    let sine_low = (near - sine) + sine_rest;
    let cosine_low = (line - cosine) + cosine_rest;
    let over = if odd { -cosine } else { sine };
    let over_low = if odd { -cosine_low } else { sine_low };
    let under = if odd { sine } else { cosine };
    let under_low = if odd { sine_low } else { cosine_low };
    let ratio = over / under;
    let left = (over - ratio * under) - f64_product_error(ratio, under);
    let found = ratio + ((left + over_low) - ratio * under_low) / under;
    if value < 0.0 { -found } else { found }
}
"#;

/// The digits of `2 / pi` behind the point, to the base `2^24`.
const TWO_OVER_PI_DIGIT_SOURCE: &str = r#"
@id("MODULE.f64_two_over_pi_digit")
fn f64_two_over_pi_digit(at: i64) -> f64
{
    match at {
        1 => 10680707.0,
        2 => 7228996.0,
        3 => 1387004.0,
        4 => 2578385.0,
        5 => 16069853.0,
        6 => 12639074.0,
        7 => 9804092.0,
        8 => 4427841.0,
        9 => 16666979.0,
        10 => 11263675.0,
        11 => 12935607.0,
        12 => 2387514.0,
        13 => 4345298.0,
        14 => 14681673.0,
        15 => 3074569.0,
        16 => 13734428.0,
        17 => 16653803.0,
        18 => 1880361.0,
        19 => 10960616.0,
        20 => 8533493.0,
        21 => 3062596.0,
        22 => 8710556.0,
        23 => 7349940.0,
        24 => 6258241.0,
        25 => 3772886.0,
        26 => 3769171.0,
        27 => 3798172.0,
        28 => 8675211.0,
        29 => 12450088.0,
        30 => 3874808.0,
        31 => 9961438.0,
        32 => 366607.0,
        33 => 15675153.0,
        34 => 9132554.0,
        35 => 7151469.0,
        36 => 3571407.0,
        37 => 2607881.0,
        38 => 12013382.0,
        39 => 4155038.0,
        40 => 6285869.0,
        41 => 7677882.0,
        42 => 13102053.0,
        43 => 15825725.0,
        44 => 473591.0,
        45 => 9065106.0,
        46 => 15363067.0,
        47 => 6271263.0,
        48 => 9264392.0,
        49 => 5636912.0,
        _ => 0.0,
    }
}
"#;

/// Below `2^-30` the cube is under a quarter of the last place.
const ASIN_SOURCE: &str = r#"
@id("MODULE.f64_asin")
fn f64_asin(value: f64) -> f64
{
    if !(f64_abs(value) <= 1.0) {
        return 0.0 / 0.0;
    }
    if f64_abs(value) < 9.313225746154785e-10 {
        return value;
    }
    let found = f64_angle_of_legs(f64_abs(value), 0.0, f64_other_leg(value), f64_other_leg_low(value));
    if value < 0.0 { -found } else { found }
}
"#;

const ACOS_SOURCE: &str = r#"
@id("MODULE.f64_acos")
fn f64_acos(value: f64) -> f64
{
    if !(f64_abs(value) <= 1.0) {
        return 0.0 / 0.0;
    }
    f64_angle_of_legs(f64_other_leg(value), f64_other_leg_low(value), value, 0.0)
}
"#;

const ATAN_SOURCE: &str = r#"
@id("MODULE.f64_atan")
fn f64_atan(value: f64) -> f64
{
    if value == 0.0 || value != value {
        return value;
    }
    let found = f64_angle_of_legs(f64_abs(value), 0.0, 1.0, 0.0);
    if value < 0.0 { -found } else { found }
}
"#;

/// The signs of zeros and the infinities count as in C.
const ATAN2_SOURCE: &str = r#"
@id("MODULE.f64_atan2")
fn f64_atan2(y: f64, x: f64) -> f64
{
    if x != x || y != y {
        return x + y;
    }
    let mut up = f64_abs(y);
    let mut along = x;
    if up > 1.7976931348623157e308 && f64_abs(x) > 1.7976931348623157e308 {
        up = 1.0;
        along = if x < 0.0 { -1.0 } else { 1.0 };
    }
    if up == 0.0 && x == 0.0 {
        along = 1.0 / x;
    }
    let found = f64_angle_of_legs(up, 0.0, along, 0.0);
    if y < 0.0 || (y == 0.0 && 1.0 / y < 0.0) { -found } else { found }
}
"#;

/// `sqrt(1 - value^2)`, and what its rounding lost.
const OTHER_LEG_SOURCE: &str = r#"
@id("MODULE.f64_other_leg")
fn f64_other_leg(value: f64) -> f64
{
    f64_sqrt((1.0 - value) * (1.0 + value))
}
"#;

const OTHER_LEG_LOW_SOURCE: &str = r#"
@id("MODULE.f64_other_leg_low")
fn f64_other_leg_low(value: f64) -> f64
{
    let less = 1.0 - value;
    let more = 1.0 + value;
    let square = less * more;
    if square == 0.0 {
        return 0.0;
    }
    let leg = f64_sqrt(square);
    let square_low = f64_product_error(less, more) + (less * f64_sum_error(1.0, value) + more * f64_sum_error(1.0, -value));
    (((square - leg * leg) - f64_product_error(leg, leg)) + square_low) / (2.0 * leg)
}
"#;

/// The angle from 0 to `pi` with the two legs, each given in two parts. The
/// shorter leg over the longer is near an eighth `k`; with `t` the tangent,
/// `atan t = atan k + atan((t - k) / (1 + k t))`, whose argument `z` is at most
/// 1/16. The powers of two keep the products in range.
const ANGLE_OF_LEGS_SOURCE: &str = r#"
@id("MODULE.f64_angle_of_legs")
fn f64_angle_of_legs(up: f64, up_low: f64, along: f64, along_low: f64) -> f64
{
    let size = f64_abs(along);
    let steep = up > size;
    let mut n = if steep { size } else { up };
    let mut d = if steep { up } else { size };
    let mut n_low = if steep { along_low } else { up_low };
    let mut d_low = if steep { up_low } else { along_low };
    if along < 0.0 {
        if steep {
            n_low = -n_low;
        } else {
            d_low = -d_low;
        }
    }
    let mut z = n / d;
    let mut z_rest = 0.0;
    let mut step = 0;
    if z > 9.313225746154785e-10 {
        let mut scale = 1.0;
        if d > 1.0e150 {
            scale = 2.409919865102884e-181;
        } else if d < 1.0e-150 {
            scale = 4.149515568880993e180;
        }
        n = n * scale;
        d = d * scale;
        let part = f64_floor(z * 8.0 + 0.5);
        step = i64_from_f64(part);
        let k = part * 0.125;
        let less = -(k * d);
        let more = k * n;
        let over = n + less;
        let over_low = (f64_sum_error(n, less) - f64_product_error(k, d)) + (n_low - k * d_low) * scale;
        let under = d + more;
        let under_low = (f64_sum_error(d, more) + f64_product_error(k, n)) + (d_low + k * n_low) * scale;
        z = over / under;
        let left = (over - z * under) - f64_product_error(z, under);
        let s = z * z;
        z_rest = ((left + over_low) - z * under_low) / under + z * s * (-0.3333333333333333 + s * (0.2 + s * (-0.14285714285714285 + s * (0.1111111111111111 + s * (-0.09090909090909091 + s * (0.07692307692307693 + s * (-0.06666666666666667 + s * (0.058823529411764705))))))));
    }
    let turned = steep != (along < 0.0);
    let base = if steep { 1.5707963267948966 } else if along < 0.0 { 3.141592653589793 } else { 0.0 };
    let base_low = base * 3.8981718325193755e-17;
    let mut whole = f64_eighth_angle(step);
    let mut whole_low = f64_eighth_angle_low(step) + z_rest;
    if turned {
        whole = -whole;
        whole_low = -whole_low;
        z = -z;
    }
    let first = base + whole;
    let second = first + z;
    second + ((f64_sum_error(base, whole) + f64_sum_error(first, z)) + (base_low + whole_low))
}
"#;

/// `atan(at / 8)`, and what its rounding lost.
const EIGHTH_ANGLE_SOURCE: &str = r#"
@id("MODULE.f64_eighth_angle")
fn f64_eighth_angle(at: i64) -> f64
{
    match at {
        1 => 0.12435499454676144,
        2 => 0.24497866312686414,
        3 => 0.35877067027057225,
        4 => 0.4636476090008061,
        5 => 0.5585993153435624,
        6 => 0.6435011087932844,
        7 => 0.7188299996216245,
        8 => 0.7853981633974483,
        _ => 0.0,
    }
}
"#;

const EIGHTH_ANGLE_LOW_SOURCE: &str = r#"
@id("MODULE.f64_eighth_angle_low")
fn f64_eighth_angle_low(at: i64) -> f64
{
    match at {
        1 => -3.1253241424539383e-18,
        2 => 1.0698755618734451e-17,
        3 => -2.4623815582638635e-17,
        4 => 2.2698777452961687e-17,
        5 => -5.4556305485916264e-18,
        6 => 1.5834785051444286e-17,
        7 => -2.1478388444456983e-17,
        8 => 3.061616997868383e-17,
        _ => 0.0,
    }
}
"#;

/// `(v + rest) / root` for the hyperbolic sine `v + rest`, written as `v` and a
/// correction, so that `v` itself is rounded once.
const TANH_SOURCE: &str = r#"
@id("MODULE.f64_tanh")
fn f64_tanh(value: f64) -> f64
{
    if value == 0.0 {
        return value;
    }
    let size = f64_abs(value);
    if size < 1.0 {
        let s = value * value;
        let rest = value * s * (0.16666666666666666 + s * (0.008333333333333333 + s * (0.0001984126984126984 + s * (2.7557319223985893e-6 + s * (2.505210838544172e-8 + s * (1.6059043836821613e-10 + s * (7.647163731819816e-13 + s * (2.8114572543455206e-15 + s * (8.22063524662433e-18 + s * (1.9572941063391263e-20))))))))));
        let sine = value + rest;
        let square = sine * sine;
        let root = f64_sqrt(1.0 + square);
        return value + (rest - value * (square / (1.0 + root))) / root;
    }
    let found = 1.0 - 2.0 / (f64_exp_sum(2.0 * size, 0.0) + 1.0);
    if value < 0.0 { -found } else { found }
}
"#;

/// The series below one; above, half of `e^size` less its inverse. Half is taken
/// in the exponent, so only a result beyond `f64` overflows.
const SINH_SOURCE: &str = r#"
@id("MODULE.f64_sinh")
fn f64_sinh(value: f64) -> f64
{
    let size = f64_abs(value);
    if size < 1.0 {
        let s = value * value;
        return value + value * s * (0.16666666666666666 + s * (0.008333333333333333 + s * (0.0001984126984126984 + s * (2.7557319223985893e-6 + s * (2.505210838544172e-8 + s * (1.6059043836821613e-10 + s * (7.647163731819816e-13 + s * (2.8114572543455206e-15 + s * (8.22063524662433e-18 + s * (1.9572941063391263e-20))))))))));
    }
    let half = f64_exp_sum(size - 0.6931471805599453, f64_sum_error(size, -0.6931471805599453) - 2.3190468138462996e-17);
    let found = half - 0.25 / half;
    if value < 0.0 { -found } else { found }
}
"#;

const COSH_SOURCE: &str = r#"
@id("MODULE.f64_cosh")
fn f64_cosh(value: f64) -> f64
{
    let size = f64_abs(value);
    let half = f64_exp_sum(size - 0.6931471805599453, f64_sum_error(size, -0.6931471805599453) - 2.3190468138462996e-17);
    half + 0.25 / half
}
"#;

/// Name, the method that `method_calls` reads for it, and source. A function
/// stands before those that it calls; the last ones are in `transcendental`.
pub(super) const FUNCTIONS: [Function; 17] = [
    ("f64_sin", "sin", SIN_SOURCE),
    ("f64_cos", "cos", COS_SOURCE),
    ("f64_tan", "tan", TAN_SOURCE),
    ("f64_circle_part", "", CIRCLE_PART_SOURCE),
    ("f64_two_over_pi_digit", "", TWO_OVER_PI_DIGIT_SOURCE),
    ("f64_asin", "asin", ASIN_SOURCE),
    ("f64_acos", "acos", ACOS_SOURCE),
    ("f64_atan", "atan", ATAN_SOURCE),
    ("f64_atan2", "atan2", ATAN2_SOURCE),
    ("f64_other_leg", "", OTHER_LEG_SOURCE),
    ("f64_other_leg_low", "", OTHER_LEG_LOW_SOURCE),
    ("f64_angle_of_legs", "", ANGLE_OF_LEGS_SOURCE),
    ("f64_eighth_angle", "", EIGHTH_ANGLE_SOURCE),
    ("f64_eighth_angle_low", "", EIGHTH_ANGLE_LOW_SOURCE),
    ("f64_tanh", "tanh", TANH_SOURCE),
    ("f64_sinh", "sinh", SINH_SOURCE),
    ("f64_cosh", "cosh", COSH_SOURCE),
];
