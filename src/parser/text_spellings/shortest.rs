//! The shortest text of an `f64` that reads back as the same value: what
//! `string_from_f64(x)`, `x.to_string()` and an `f64` value of `string_format`
//! without a precision mean (`docs/STRING-PLUS-V1.md`, case and float text).
//!
//! It is the text of Python's `repr`, but for `NaN`. As in `decimals`, only
//! `i64` and `f64` arithmetic and joined texts decide, so every engine prints
//! the same bytes. `scripts/check_f64_text.py` reads the sources from this file
//! and compares them with `repr` on random bit patterns.

use super::split::Function;

/// `f64_shortest_text(value)`.
pub(super) const SHORTEST: &str = "f64_shortest_text";

/// `f64_shortest_text(value)`. Every decimal number of up to fifteen digits is
/// alone among them in the interval that rounds to one `f64`, so an integer of
/// that size over a power of ten that gives `value` back holds its shortest
/// digits. Powers of ten up to `10^22` are exact, and IEEE-754 rounds the
/// quotient of two exact numbers to the nearest, as it does the text it stands
/// for. Every other value goes to [`EXACT_SOURCE`].
const SHORTEST_SOURCE: &str = r#"
@id("MODULE.f64_shortest_text")
fn f64_shortest_text(value: f64) -> string
{
    let size = f64_abs(value);
    let below = value < 0.0 || value == 0.0 && 1.0 / value < 0.0;
    if !(size <= 1.7976931348623157e308) {
        return f64_large_text(value, 1.0);
    }
    let mut scale = 1.0;
    let mut power = 0;
    let mut whole = f64_floor(size);
    if size >= 1.0e-7 {
        while whole < 1.0e15 && whole / scale != size && power < 22 {
            scale = scale * 10.0;
            power = power + 1;
            whole = f64_floor(size * scale + 0.5);
        }
    }
    if whole < 1.0e15 && whole / scale == size {
        f64_placed_text(below, i64_from_f64(whole), 0 - power)
    } else {
        f64_exact_text(below, size)
    }
}
"#;

/// The shortest digits by integers. `size` is `mantissa * 2^twos`; four times
/// the mantissa and half the distance to the next `f64` are multiplied by the
/// same powers of two or five, which are powers of ten once `tens` counts them,
/// in four `i64` of fifteen decimal digits each. The top one ends with fifteen
/// digits. A number that fits is exact, which covers every tie; from one that
/// does not, only digits behind the 45th are dropped, and no `f64` comes that
/// near to a boundary.
///
/// Then the nearest number of `count` digits is taken if it lies in the interval
/// that rounds to `size`, or else the one on the other side of `size`: from
/// fifteen digits on, and from one digit on below `2^-1022`, where the interval
/// is wider. A bound belongs to the interval where the mantissa is even. At a
/// power of two the interval is half as wide below.
const EXACT_SOURCE: &str = r#"
@id("MODULE.f64_exact_text")
fn f64_exact_text(below: bool, size: f64) -> string
{
    let mut m = size;
    let mut twos = 0;
    while m >= 3.868562622766813e25 {
        m = m * 2.3283064365386963e-10;
        twos = twos + 32;
    }
    while m >= 9007199254740992.0 {
        m = m * 0.5;
        twos = twos + 1;
    }
    while m < 1048576.0 {
        m = m * 4294967296.0;
        twos = twos - 32;
    }
    while m < 17592186044416.0 {
        m = m * 256.0;
        twos = twos - 8;
    }
    while m < 4503599627370496.0 {
        m = m * 2.0;
        twos = twos - 1;
    }
    let mantissa = i64_from_f64(m);
    let small = twos < -1074;
    let halved = mantissa == 4503599627370496 && twos > -1074;
    let mut unit = mantissa;
    let mut gap = 2;
    let mut deep = twos;
    while deep < -1074 {
        unit = unit / 2;
        gap = gap * 2;
        deep = deep + 1;
    }
    let even = unit % 2 == 0;
    twos = twos - 2;
    let four = mantissa * 4;
    let mut a0 = four % 1000000000000000;
    let mut a1 = four / 1000000000000000;
    let mut a2 = 0;
    let mut a3 = 0;
    let mut b0 = gap % 1000000000000000;
    let mut b1 = gap / 1000000000000000;
    let mut b2 = 0;
    let mut b3 = 0;
    let mut tens = if twos < 0 { twos } else { 0 };
    let mut rest = twos;
    while rest != 0 || a3 < 100000000000000 {
        let mut factor = 10;
        if rest >= 13 {
            factor = 8192;
            rest = rest - 13;
        } else if rest > 0 {
            factor = 2;
            rest = rest - 1;
        } else if rest <= -5 {
            factor = 3125;
            rest = rest + 5;
        } else if rest < 0 {
            factor = 5;
            rest = rest + 1;
        } else {
            tens = tens - 1;
        }
        a0 = a0 * factor;
        a1 = a1 * factor + a0 / 1000000000000000;
        a0 = a0 % 1000000000000000;
        a2 = a2 * factor + a1 / 1000000000000000;
        a1 = a1 % 1000000000000000;
        a3 = a3 * factor + a2 / 1000000000000000;
        a2 = a2 % 1000000000000000;
        b0 = b0 * factor;
        b1 = b1 * factor + b0 / 1000000000000000;
        b0 = b0 % 1000000000000000;
        b2 = b2 * factor + b1 / 1000000000000000;
        b1 = b1 % 1000000000000000;
        b3 = b3 * factor + b2 / 1000000000000000;
        b2 = b2 % 1000000000000000;
        if a3 >= 1000000000000000 {
            a0 = a1;
            a1 = a2;
            a2 = a3 % 1000000000000000;
            a3 = a3 / 1000000000000000;
            b0 = b1;
            b1 = b2;
            b2 = b3 % 1000000000000000;
            b3 = b3 / 1000000000000000;
            tens = tens + 15;
        }
    }
    let h3 = if halved { b3 / 2 } else { b3 };
    let h2 = if halved { (b3 % 2 * 1000000000000000 + b2) / 2 } else { b2 };
    let h1 = if halved { (b2 % 2 * 1000000000000000 + b1) / 2 } else { b1 };
    let h0 = if halved { (b1 % 2 * 1000000000000000 + b0) / 2 } else { b0 };
    let mut count = if small { 0 } else { 14 };
    let mut cut = if small { 1000000000000000 } else { 10 };
    let mut found = 0;
    while found == 0 {
        count = count + 1;
        cut = if count == 16 { 100000000000000 } else { cut / 10 };
        let wide = count > 15;
        let first = if wide { a3 * (1000000000000000 / cut) + a2 / cut } else { a3 / cut };
        let r3 = if wide { 0 } else { a3 % cut };
        let r2 = if wide { a2 % cut } else { a2 };
        let c0 = if a0 > 0 { 1 } else { 0 };
        let u0 = c0 * 1000000000000000 - a0;
        let c1 = if a1 + c0 > 0 { 1 } else { 0 };
        let u1 = c1 * 1000000000000000 - a1 - c0;
        let c2 = if wide || r2 + c1 == 0 { 0 } else { 1 };
        let u2 = if wide { cut } else { c2 * 1000000000000000 } - r2 - c1;
        let u3 = if wide { 0 } else { cut - r3 - c2 };
        let down = f64_limb_order(r3, r2, a1, a0, h3, h2, h1, h0);
        let up = f64_limb_order(u3, u2, u1, u0, b3, b2, b1, b0);
        let falls = down < 0 || down == 0 && even;
        let rises = up < 0 || up == 0 && even;
        let near = f64_limb_order(r3, r2, a1, a0, u3, u2, u1, u0);
        if falls && (!rises || near < 0 || near == 0 && first % 2 == 0) {
            found = first;
        } else if rises {
            found = first + 1;
        }
    }
    f64_placed_text(below, found, tens + 60 - count)
}
"#;

/// The sign of `a - b` for two numbers in four parts.
const ORDER_SOURCE: &str = r#"
@id("MODULE.f64_limb_order")
fn f64_limb_order(a3: i64, a2: i64, a1: i64, a0: i64, b3: i64, b2: i64, b1: i64, b0: i64) -> i64
{
    if a3 != b3 { a3 - b3 } else if a2 != b2 { a2 - b2 } else if a1 != b1 { a1 - b1 } else { a0 - b0 }
}
"#;

/// `digits * 10^power` as Python prints it: with an exponent below `0.0001` and
/// from `1e16` on, and with `.0` behind a whole number.
const PLACED_SOURCE: &str = r#"
@id("MODULE.f64_placed_text")
fn f64_placed_text(below: bool, digits: i64, power: i64) -> string
{
    let sign = if below { "-" } else { "" };
    let mut n = digits;
    let mut shift = power;
    while n > 0 && n % 10 == 0 {
        n = n / 10;
        shift = shift + 1;
    }
    let mut top = 1;
    let mut place = if n == 0 { 1 } else { shift + 1 };
    while n / top >= 10 {
        top = top * 10;
        place = place + 1;
    }
    let mut scale = 1;
    let mut left = if shift < 0 { 0 - shift } else { shift };
    let plain = place > -4 && place <= 16;
    while plain && n > 0 && left > 0 && scale < 100000000000000000 {
        scale = scale * 10;
        left = left - 1;
    }
    if !plain {
        let head = string_concat(sign, string_from_i64(n / top));
        let whole = if top == 1 { head } else { string_concat(string_concat(head, f64_point_text(n % top, top)), string_from_i64(n % top)) };
        let size = if place > 0 { place - 1 } else { 1 - place };
        let mark = if place > 0 { if size < 10 { "e+0" } else { "e+" } } else if size < 10 { "e-0" } else { "e-" };
        string_concat(string_concat(whole, mark), string_from_i64(size))
    } else if shift >= 0 || n == 0 {
        string_concat(string_concat(sign, string_from_i64(n * scale)), ".0")
    } else if place > 0 {
        string_concat(string_concat(string_concat(sign, string_from_i64(n / scale)), f64_point_text(n % scale, scale)), string_from_i64(n % scale))
    } else {
        let zeros = if place == 0 { "0." } else if place == -1 { "0.0" } else if place == -2 { "0.00" } else { "0.000" };
        string_concat(string_concat(sign, zeros), string_from_i64(n))
    }
}
"#;

/// Name, the method that `method_calls` reads for it or `""`, and source. They
/// call functions of `decimals`, which stand behind them.
pub(super) const FUNCTIONS: [Function; 4] = [
    (SHORTEST, "", SHORTEST_SOURCE),
    ("f64_exact_text", "", EXACT_SOURCE),
    ("f64_limb_order", "", ORDER_SOURCE),
    ("f64_placed_text", "", PLACED_SOURCE),
];
