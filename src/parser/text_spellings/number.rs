//! `string_to_f64(text)`, a provided function of `split`
//! (`docs/TEXT-TOOLKIT-V1.md`, provided functions).
//!
//! The digits after the point are three `i64` of eighteen decimal digits. Each
//! doubling of them moves one binary digit into `bits`, until `bits` has the 53
//! binary digits of an `f64` and one more, which with the rest decides the
//! rounding. No step rounds before the last one, so the value is the nearest
//! `f64`, the even one of two, as for a literal, on every engine.

use super::split::Function;

const TO_F64: &str = "string_to_f64";

/// An optional `-`, digits, and optionally a point with 1 to 54 digits. The
/// digits before the point are an `i64`. Every other text is `None`.
const TO_F64_SOURCE: &str = r#"
@id("MODULE.string_to_f64")
fn string_to_f64(text: borrow str) -> Option<f64>
{
    let whole = string_from_str(text);
    let size = string_len(whole);
    let first = if string_starts_with(whole, "-") { 1 } else { 0 };
    let mut point = size;
    let mut valid = size > first;
    let mut at = first;
    while at < size {
        let code = string_byte_at(whole, at);
        if code == 46 && point == size && at > first && at + 1 < size {
            point = at;
        } else if code < 48 || code > 57 {
            valid = false;
        }
        at = at + 1;
    }
    let mut bits = -1;
    let mut high = 0;
    let mut middle = 0;
    let mut low = 0;
    if valid && size - point <= 55 {
        let padded = whole + "0000000000000000000000000000000000000000000000000000000";
        bits = match string_to_i64(string_slice(padded, first, point)) { Some(n) => n, None => -1, };
        high = match string_to_i64(string_slice(padded, point + 1, point + 19)) { Some(n) => n, None => 0, };
        middle = match string_to_i64(string_slice(padded, point + 19, point + 37)) { Some(n) => n, None => 0, };
        low = match string_to_i64(string_slice(padded, point + 37, point + 55)) { Some(n) => n, None => 0, };
    }
    let known = bits >= 0;
    let mut scale = 1.0;
    while known && bits < 9007199254740992 && (high > 0 || middle > 0 || low > 0) {
        low = low * 2;
        middle = middle * 2 + low / 1000000000000000000;
        high = high * 2 + middle / 1000000000000000000;
        bits = bits * 2 + high / 1000000000000000000;
        low = low % 1000000000000000000;
        middle = middle % 1000000000000000000;
        high = high % 1000000000000000000;
        scale = scale * 0.5;
    }
    let mut rest = high > 0 || middle > 0 || low > 0;
    while bits >= 18014398509481984 {
        rest = rest || bits % 2 == 1;
        bits = bits / 2;
        scale = scale * 2.0;
    }
    if bits >= 9007199254740992 {
        let half = bits / 2;
        let up = bits % 2 == 1 && (rest || half % 2 == 1);
        bits = if up { half + 1 } else { half };
        scale = scale * 2.0;
    }
    let magnitude = f64_from_i64(bits) * scale;
    let value = if first == 1 { -magnitude } else { magnitude };
    if known { Some(value) } else { None }
}
"#;

/// Name, the method that `method_calls` reads for it or `""`, and source.
pub(super) const FUNCTIONS: [Function; 1] = [(TO_F64, "", TO_F64_SOURCE)];
