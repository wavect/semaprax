//! `string_to_f64(text)`, a provided function of `split`
//! (`docs/TEXT-TOOLKIT-V1.md`, provided functions).
//!
//! It reads the texts that `f64_shortest_text` writes and gives the nearest
//! `f64`, the even one of two, as for a literal. Only `i64` arithmetic decides,
//! so every engine reads the same value. `scripts/check_f64_text.py` reads the
//! sources from this file and compares them with Python's `float`.

use super::split::Function;

pub(super) const TO_F64: &str = "string_to_f64";

/// An optional `-`, digits, optionally a point with digits, and optionally an
/// `e` or `E` with an optional sign and digits. Every other text is `None`.
///
/// The first eighteen digits that count are `digits`, with `power` for the power
/// of ten. Digits behind them only matter where the two numbers of eighteen
/// digits around the text are two different `f64`; then the whole text decides.
const TO_F64_SOURCE: &str = r#"
@id("MODULE.string_to_f64")
fn string_to_f64(text: borrow str) -> Option<f64>
{
    let whole = string_from_str(text);
    let size = string_len(whole);
    let first = if string_starts_with(whole, "-") { 1 } else { 0 };
    let mut digits = 0;
    let mut power = 0;
    let mut more = false;
    let mut start = size;
    let mut point = size;
    let mut end = size;
    let mut raised = 0;
    let mut lowers = false;
    let mut open = true;
    let mut valid = true;
    let mut at = first;
    while at < size {
        let code = string_byte_at(whole, at);
        if code >= 48 && code <= 57 {
            open = false;
            if end < size {
                raised = if raised < 100000000 { raised * 10 + code - 48 } else { raised };
            } else if digits < 100000000000000000 {
                start = if digits == 0 { at } else { start };
                digits = digits * 10 + code - 48;
                power = if point < size { power - 1 } else { power };
            } else {
                more = more || code > 48;
                power = if point < size { power } else { power + 1 };
            }
        } else if open {
            valid = false;
        } else if code == 46 && point == size && end == size {
            point = at;
            open = true;
        } else if (code == 101 || code == 69) && end == size {
            end = at;
            open = true;
            let sign = if at + 1 < size { string_byte_at(whole, at + 1) } else { 0 };
            lowers = sign == 45;
            at = if sign == 45 || sign == 43 { at + 1 } else { at };
        } else {
            valid = false;
        }
        at = at + 1;
    }
    valid = valid && !open;
    power = if lowers { power - raised } else { power + raised };
    let mut magnitude = if valid { f64_near_decimal(digits, power) } else { 0.0 };
    if valid && more {
        let above = f64_near_decimal(digits + 1, power);
        if above > magnitude {
            let kept = if point > start && point < end { string_concat(string_slice(whole, start, point), string_slice(whole, point + 1, end)) } else { string_slice(whole, start, end) };
            magnitude = if f64_text_rounds_up(kept, power + 18, magnitude) { above } else { magnitude };
        }
    }
    let value = if first == 1 { -magnitude } else { magnitude };
    if valid { Some(value) } else { None }
}
"#;

/// The `f64` nearest to `digits * 10^power`, for up to eighteen digits. The
/// number is six `i64` of 31 binary digits each times `2^twos`; it is multiplied
/// or divided by `10^9` and by ten, and what does not fit is dropped behind the
/// 155th binary digit. A number halfway between two `f64` fits, and no other one
/// of eighteen digits comes nearer to a halfway point than `2^-126` of itself.
const NEAR_SOURCE: &str = r#"
@id("MODULE.f64_near_decimal")
fn f64_near_decimal(digits: i64, power: i64) -> f64
{
    if digits == 0 || power < -345 {
        return 0.0;
    }
    if power > 310 {
        return 1.0e308 * 10.0;
    }
    let mut twos = if digits < 2147483648 { -31 } else { 0 };
    let mut d5 = if twos < 0 { digits } else { digits / 2147483648 };
    let mut d4 = if twos < 0 { 0 } else { digits % 2147483648 };
    let mut d3 = 0;
    let mut d2 = 0;
    let mut d1 = 0;
    let mut d0 = 0;
    let mut left = power;
    while left > 0 {
        let factor = if left >= 9 { 1000000000 } else { 10 };
        left = if left >= 9 { left - 9 } else { left - 1 };
        d0 = d0 * factor;
        d1 = d1 * factor + d0 / 2147483648;
        d2 = d2 * factor + d1 / 2147483648;
        d3 = d3 * factor + d2 / 2147483648;
        d4 = d4 * factor + d3 / 2147483648;
        d5 = d5 * factor + d4 / 2147483648;
        d0 = d0 % 2147483648;
        d1 = d1 % 2147483648;
        d2 = d2 % 2147483648;
        d3 = d3 % 2147483648;
        d4 = d4 % 2147483648;
        if d5 >= 2147483648 {
            d0 = d1;
            d1 = d2;
            d2 = d3;
            d3 = d4;
            d4 = d5 % 2147483648;
            d5 = d5 / 2147483648;
            twos = twos + 31;
        }
    }
    while left < 0 {
        let factor = if left <= -9 { 1000000000 } else { 10 };
        left = if left <= -9 { left + 9 } else { left + 1 };
        d4 = d5 % factor * 2147483648 + d4;
        d3 = d4 % factor * 2147483648 + d3;
        d2 = d3 % factor * 2147483648 + d2;
        d1 = d2 % factor * 2147483648 + d1;
        d0 = d1 % factor * 2147483648 + d0;
        let below = d0 % factor * 2147483648 / factor;
        d5 = d5 / factor;
        d4 = d4 / factor;
        d3 = d3 / factor;
        d2 = d2 / factor;
        d1 = d1 / factor;
        d0 = d0 / factor;
        if d5 == 0 {
            d5 = d4;
            d4 = d3;
            d3 = d2;
            d2 = d1;
            d1 = d0;
            d0 = below;
            twos = twos - 31;
        }
    }
    let mut head = d5 * 2147483648 + d4;
    while head < 2305843009213693952 {
        d3 = d3 * 2;
        head = head * 2 + d3 / 2147483648;
        d3 = d3 % 2147483648;
        twos = twos - 1;
    }
    let mut rest = d3 > 0 || d2 > 0 || d1 > 0 || d0 > 0;
    while twos < -1083 {
        rest = rest || head % 2 == 1;
        head = head / 2;
        twos = twos + 1;
    }
    let half = head % 512;
    let whole = head / 512;
    let up = half > 256 || half == 256 && (rest || whole % 2 == 1);
    let mut value = f64_from_i64(if up { whole + 1 } else { whole });
    twos = twos + 9;
    while twos >= 32 {
        value = value * 4294967296.0;
        twos = twos - 32;
    }
    while twos > 0 {
        value = value * 2.0;
        twos = twos - 1;
    }
    while twos <= -32 {
        value = value * 2.3283064365386963e-10;
        twos = twos + 32;
    }
    while twos < 0 {
        value = value * 0.5;
        twos = twos + 1;
    }
    value
}
"#;

/// Whether `0.digits * 10^place`, which lies between `size` and the next `f64`,
/// rounds to the next one: it is above the number halfway, or that number, and
/// `size` is odd. The number halfway is written out in full, up to 767 digits.
const ROUNDS_UP_SOURCE: &str = r#"
@id("MODULE.f64_text_rounds_up")
fn f64_text_rounds_up(digits: string, place: i64, size: f64) -> bool
{
    let mut m = size;
    let mut twos = -1;
    while m < 4503599627370496.0 && twos > -1075 {
        m = m * 2.0;
        twos = twos - 1;
    }
    while m >= 9007199254740992.0 {
        m = m * 0.5;
        twos = twos + 1;
    }
    let mantissa = i64_from_f64(m);
    let mut half = string_from_i64(mantissa * 2 + 1);
    let mut left = twos;
    while left != 0 {
        let factor = if left >= 30 { 1073741824 } else if left > 0 { 2 } else if left <= -13 { 1220703125 } else { 5 };
        left = if left >= 30 { left - 30 } else if left > 0 { left - 1 } else if left <= -13 { left + 13 } else { left + 1 };
        half = f64_long_product(half, factor);
    }
    let known = string_len(digits);
    let length = string_len(half);
    let point = if twos < 0 { length + twos } else { length };
    let mut order = place - point;
    let mut at = 0;
    while order == 0 && (at < known || at < length) {
        let left_digit = if at < known { string_byte_at(digits, at) } else { 48 };
        let right_digit = if at < length { string_byte_at(half, at) } else { 48 };
        order = left_digit - right_digit;
        at = at + 1;
    }
    order > 0 || order == 0 && mantissa % 2 == 1
}
"#;

/// The digits of a whole number times `factor`, nine at a time.
const PRODUCT_SOURCE: &str = r#"
@id("MODULE.f64_long_product")
fn f64_long_product(digits: string, factor: i64) -> string
{
    let mut done = "";
    let mut over = 0;
    let mut end = string_len(digits);
    while end > 0 {
        let start = if end > 9 { end - 9 } else { 0 };
        let part = match string_to_i64(string_slice(digits, start, end)) { Some(n) => n, None => 0, };
        let grown = part * factor + over;
        over = grown / 1000000000;
        done = string_concat(string_slice(string_from_i64(1000000000 + grown % 1000000000), 1, 10), done);
        end = start;
    }
    let all = string_concat(string_from_i64(over), done);
    let size = string_len(all);
    let mut first = 0;
    while first + 1 < size && string_byte_at(all, first) == 48 {
        first = first + 1;
    }
    string_slice(all, first, size)
}
"#;

/// Name, the method that `method_calls` reads for it or `""`, and source. A
/// function stands before those that it calls.
pub(super) const FUNCTIONS: [Function; 4] = [
    (TO_F64, "", TO_F64_SOURCE),
    ("f64_near_decimal", "", NEAR_SOURCE),
    ("f64_text_rounds_up", "", ROUNDS_UP_SOURCE),
    ("f64_long_product", "", PRODUCT_SOURCE),
];
