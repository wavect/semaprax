//! The text of an `f64`: what `string_from_f64(x)`, an `f64` value of
//! `string_format` and a field such as `{:.2}` mean (`docs/STRING-PLUS-V1.md`,
//! case and float text).
//!
//! `string_from_f64(x)` is `f64_fixed_text(x, 1000000.0)` and `{:.2}` is
//! `f64_fixed_text(x, 100.0)`, a provided function of `split`. Only the parse
//! knows that a value is an `f64`, so it asks for the function as a method call
//! does. Every finite value has a text, and so do NaN and the infinities. The
//! functions use `i64` and `f64` arithmetic and joined texts alone, so every
//! engine prints the same bytes.

use super::split::Function;

/// `f64_fixed_text(value, scale)`; `scale` is a power of ten.
pub(super) const FIXED: &str = "f64_fixed_text";

/// `value` with the decimals of `scale`, a power of ten up to 10^17: the decimal
/// number nearest to the exact value, and of two as near the one whose last digit
/// is even. `f64_scaled_round` (`roots`) decides, as for `f64_round_to`. Without
/// decimals the last digit is in the whole part, so that is what it rounds. Its
/// product is below 2^53; a larger one is whole and even, and what it lost is a
/// multiple of 2^-39 and below 9, so the sum with 16 is exact, positive and as
/// even. A negative value keeps its sign where it rounds to zero, and so does
/// `-0.0`, which only a division tells from `0.0`. From 2^53 on an `f64` has no
/// fraction.
const FIXED_SOURCE: &str = r#"
@id("MODULE.f64_fixed_text")
fn f64_fixed_text(value: f64, scale: f64) -> string
{
    let size = f64_abs(value);
    if size < 9007199254740992.0 {
        let floor = if scale > 1.0 { f64_floor(size) } else { f64_scaled_round(size, 1.0) };
        let rest = if scale > 1.0 { size - floor } else { 0.0 };
        let tail = rest * scale;
        let scaled = if tail < 9007199254740992.0 { i64_from_f64(f64_scaled_round(rest, scale)) } else { i64_from_f64(tail) + i64_from_f64(f64_scaled_round(f64_product_error(rest, scale) + 16.0, 1.0)) - 16 };
        let carry = scaled >= i64_from_f64(scale);
        let whole = i64_from_f64(if carry { floor + 1.0 } else { floor });
        let part = if carry { 0 } else { scaled };
        let sign = if value < 0.0 || value == 0.0 && 1.0 / value < 0.0 { "-" } else { "" };
        let text = string_concat(sign, string_from_i64(whole));
        if scale > 1.0 {
            string_concat(string_concat(text, f64_point_text(part, i64_from_f64(scale))), string_from_i64(part))
        } else {
            text
        }
    } else {
        f64_large_text(value, scale)
    }
}
"#;

/// A magnitude from 2^53 on with zeros as its decimals, and the values that are
/// no number: `inf`, `-inf` and `NaN`, which have no decimals.
const LARGE_SOURCE: &str = r#"
@id("MODULE.f64_large_text")
fn f64_large_text(value: f64, scale: f64) -> string
{
    let size = f64_abs(value);
    let sign = if value < 0.0 { "-" } else { "" };
    if size <= 1.7976931348623157e308 {
        let text = string_concat(sign, f64_whole_text(size));
        if scale > 1.0 { string_concat(string_concat(text, f64_point_text(0, i64_from_f64(scale))), "0") } else { text }
    } else if value == value {
        string_concat(sign, "inf")
    } else {
        "NaN"
    }
}
"#;

/// The point and the zeros before `part`, whose digits the caller prints.
const POINT_SOURCE: &str = r#"
@id("MODULE.f64_point_text")
fn f64_point_text(part: i64, scale: i64) -> string
{
    let least = if part > 0 { part } else { 1 };
    if least * 10 >= scale { "." } else if least * 100 >= scale { ".0" } else if least * 1000 >= scale { ".00" } else if least * 10000 >= scale { ".000" } else if least * 100000 >= scale { ".0000" } else if least * 1000000 >= scale { ".00000" } else if least * 10000000 >= scale { ".000000" } else if least * 100000000 >= scale { ".0000000" } else if least * 1000000000 >= scale { ".00000000" } else if least * 10000000000 >= scale { ".000000000" } else if least * 100000000000 >= scale { ".0000000000" } else if least * 1000000000000 >= scale { ".00000000000" } else if least * 10000000000000 >= scale { ".000000000000" } else if least * 100000000000000 >= scale { ".0000000000000" } else if least * 1000000000000000 >= scale { ".00000000000000" } else if least * 10000000000000000 >= scale { ".000000000000000" } else { ".0000000000000000" }
}
"#;

/// Every digit of a finite integer of `f64`. The loop takes powers of two off
/// until the rest is below 2^53, then multiplies them back into 21 `i64` of
/// fifteen decimal digits, which hold the 309 digits of the largest `f64`. No
/// step rounds.
const WHOLE_SOURCE: &str = r#"
@id("MODULE.f64_whole_text")
fn f64_whole_text(whole: f64) -> string
{
    let mut m = whole;
    let mut twos = 0;
    while m >= 9007199254740992.0 {
        m = m * 0.5;
        twos = twos + 1;
    }
    let low = i64_from_f64(m);
    let mut a0 = low % 1000000000000000;
    let mut a1 = low / 1000000000000000;
    let mut a2 = 0;
    let mut a3 = 0;
    let mut a4 = 0;
    let mut a5 = 0;
    let mut a6 = 0;
    let mut a7 = 0;
    let mut a8 = 0;
    let mut a9 = 0;
    let mut a10 = 0;
    let mut a11 = 0;
    let mut a12 = 0;
    let mut a13 = 0;
    let mut a14 = 0;
    let mut a15 = 0;
    let mut a16 = 0;
    let mut a17 = 0;
    let mut a18 = 0;
    let mut a19 = 0;
    let mut a20 = 0;
    while twos > 0 {
        let mut factor = 1;
        while twos > 0 && factor < 8192 {
            factor = factor * 2;
            twos = twos - 1;
        }
        a0 = a0 * factor;
        a1 = a1 * factor + a0 / 1000000000000000;
        a0 = a0 % 1000000000000000;
        a2 = a2 * factor + a1 / 1000000000000000;
        a1 = a1 % 1000000000000000;
        a3 = a3 * factor + a2 / 1000000000000000;
        a2 = a2 % 1000000000000000;
        a4 = a4 * factor + a3 / 1000000000000000;
        a3 = a3 % 1000000000000000;
        a5 = a5 * factor + a4 / 1000000000000000;
        a4 = a4 % 1000000000000000;
        a6 = a6 * factor + a5 / 1000000000000000;
        a5 = a5 % 1000000000000000;
        a7 = a7 * factor + a6 / 1000000000000000;
        a6 = a6 % 1000000000000000;
        a8 = a8 * factor + a7 / 1000000000000000;
        a7 = a7 % 1000000000000000;
        a9 = a9 * factor + a8 / 1000000000000000;
        a8 = a8 % 1000000000000000;
        a10 = a10 * factor + a9 / 1000000000000000;
        a9 = a9 % 1000000000000000;
        a11 = a11 * factor + a10 / 1000000000000000;
        a10 = a10 % 1000000000000000;
        a12 = a12 * factor + a11 / 1000000000000000;
        a11 = a11 % 1000000000000000;
        a13 = a13 * factor + a12 / 1000000000000000;
        a12 = a12 % 1000000000000000;
        a14 = a14 * factor + a13 / 1000000000000000;
        a13 = a13 % 1000000000000000;
        a15 = a15 * factor + a14 / 1000000000000000;
        a14 = a14 % 1000000000000000;
        a16 = a16 * factor + a15 / 1000000000000000;
        a15 = a15 % 1000000000000000;
        a17 = a17 * factor + a16 / 1000000000000000;
        a16 = a16 % 1000000000000000;
        a18 = a18 * factor + a17 / 1000000000000000;
        a17 = a17 % 1000000000000000;
        a19 = a19 * factor + a18 / 1000000000000000;
        a18 = a18 % 1000000000000000;
        a20 = a20 * factor + a19 / 1000000000000000;
        a19 = a19 % 1000000000000000;
    }
    f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text(f64_limb_text("", a20), a19), a18), a17), a16), a15), a14), a13), a12), a11), a10), a9), a8), a7), a6), a5), a4), a3), a2), a1), a0)
}
"#;

/// `limb` behind the digits `above`, with its leading zeros unless it is the
/// first that prints.
const LIMB_SOURCE: &str = r#"
@id("MODULE.f64_limb_text")
fn f64_limb_text(above: string, limb: i64) -> string
{
    let first = string_len(above) == 0;
    if first && limb == 0 {
        above
    } else if first {
        string_from_i64(limb)
    } else {
        let zeros = if limb < 10 { "00000000000000" } else if limb < 100 { "0000000000000" } else if limb < 1000 { "000000000000" } else if limb < 10000 { "00000000000" } else if limb < 100000 { "0000000000" } else if limb < 1000000 { "000000000" } else if limb < 10000000 { "00000000" } else if limb < 100000000 { "0000000" } else if limb < 1000000000 { "000000" } else if limb < 10000000000 { "00000" } else if limb < 100000000000 { "0000" } else if limb < 1000000000000 { "000" } else if limb < 10000000000000 { "00" } else if limb < 100000000000000 { "0" } else { "" };
        string_concat(string_concat(above, zeros), string_from_i64(limb))
    }
}
"#;

/// The calls that a value becomes [`FIXED`] in. No name of a method is read.
pub(super) const WRITTEN: [&str; 2] = ["string_format", "string_from_f64"];

/// The calls that become a `string_format` where they have a template, a
/// literal with a `{` (`println`).
pub(super) const PRINTED: [&str; 4] = ["println", "print", "eprintln", "eprint"];

/// Name, the method that `method_calls` reads for it or `""`, and source. A
/// function stands before those that it calls.
pub(super) const FUNCTIONS: [Function; 5] = [
    (FIXED, "", FIXED_SOURCE),
    ("f64_large_text", "", LARGE_SOURCE),
    ("f64_point_text", "", POINT_SOURCE),
    ("f64_whole_text", "", WHOLE_SOURCE),
    ("f64_limb_text", "", LIMB_SOURCE),
];
