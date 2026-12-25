//! The text of an `f64` and the `f64` of a text, as the provided functions
//! `f64_shortest_text` and `string_to_f64` give them. `scripts/check_f64_text.py
//! --interpreter` compares this file and both sources with Python on the same
//! values; `tests` compares it with the sources in the interpreter.

/// The steps of one call of `f64_shortest_text`, whatever the value is.
pub(super) const TEXT_STEPS: usize = 100;
/// The steps of one call of `string_to_f64`, and one more for each byte.
pub(super) const NUMBER_STEPS: usize = 100;

/// The shortest digits that read back as `value`, placed as Python places them.
/// Of two numbers with so few digits that are equally near, the standard library
/// takes the upper one, and this text the even one, as rounding to as many digits
/// does.
pub(super) fn shortest_text(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let mut raised = format!("{value:e}");
    let count = raised.bytes().take_while(|byte| *byte != b'e');
    let count = count.filter(u8::is_ascii_digit).count();
    let nearest = format!("{value:.*e}", count.saturating_sub(1));
    if nearest.parse() == Ok(value) {
        raised = nearest;
    }
    let (digits, power) = raised.split_once('e').unwrap_or((&raised, "0"));
    let power = power.parse::<i32>().unwrap_or(0);
    if !(-4..16).contains(&power) {
        let sign = if power < 0 { '-' } else { '+' };
        return format!("{digits}e{sign}{:02}", power.abs());
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let mut digits = digits.replace(['-', '.'], "");
    if power < 0 {
        digits.insert_str(0, &"0".repeat(power.unsigned_abs() as usize));
    }
    let point = power.max(0) as usize + 1;
    while digits.len() <= point {
        digits.push('0');
    }
    digits.insert(point, '.');
    digits.insert_str(0, sign);
    digits
}

/// An optional `-`, digits, optionally a point with digits, and optionally an
/// exponent with an optional sign and digits.
pub(super) fn number(text: &str) -> Option<f64> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let size = text.strip_prefix('-').unwrap_or(text);
    let (plain, power) = size.split_once(['e', 'E']).unwrap_or((size, "0"));
    let (whole, part) = plain.split_once('.').unwrap_or((plain, "0"));
    let power = power.strip_prefix(['+', '-']).unwrap_or(power);
    (digits(whole) && digits(part) && digits(power))
        .then(|| text.parse().ok())
        .flatten()
}
