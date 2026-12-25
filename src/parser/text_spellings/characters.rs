//! `string_trim_chars`, `string_trim_start`, `string_trim_end`, `string_chars`
//! and `string_to_i64_radix`, provided functions of `split`
//! (`docs/TEXT-TOOLKIT-V1.md`, provided functions).

use super::split::Function;

pub(in crate::parser) const CHARS: &str = "string_chars";

/// `text` from its first to its last character outside `set`.
const TRIM_CHARS_SOURCE: &str = r#"
@id("MODULE.string_trim_chars")
fn string_trim_chars(text: borrow str, set: borrow str) -> string
{
    let whole = string_from_str(text);
    let drop = string_from_str(set);
    let mut start = 0;
    let mut end = string_len(whole);
    let mut open = true;
    while open && start < end {
        let mut next = start + 1;
        while next < end && string_byte_at(whole, next) >= 128 && string_byte_at(whole, next) < 192 {
            next = next + 1;
        }
        open = string_contains(drop, string_slice(whole, start, next));
        start = if open { next } else { start };
    }
    open = true;
    while open && start < end {
        let mut last = end - 1;
        while string_byte_at(whole, last) >= 128 && string_byte_at(whole, last) < 192 {
            last = last - 1;
        }
        open = string_contains(drop, string_slice(whole, last, end));
        end = if open { last } else { end };
    }
    string_slice(whole, start, end)
}
"#;

/// `text` from its first character outside `set`.
const TRIM_START_SOURCE: &str = r#"
@id("MODULE.string_trim_start")
fn string_trim_start(text: borrow str, set: borrow str) -> string
{
    let whole = string_from_str(text);
    let drop = string_from_str(set);
    let mut start = 0;
    let end = string_len(whole);
    let mut open = true;
    while open && start < end {
        let mut next = start + 1;
        while next < end && string_byte_at(whole, next) >= 128 && string_byte_at(whole, next) < 192 {
            next = next + 1;
        }
        open = string_contains(drop, string_slice(whole, start, next));
        start = if open { next } else { start };
    }
    string_slice(whole, start, end)
}
"#;

/// `text` up to its last character outside `set`.
const TRIM_END_SOURCE: &str = r#"
@id("MODULE.string_trim_end")
fn string_trim_end(text: borrow str, set: borrow str) -> string
{
    let whole = string_from_str(text);
    let drop = string_from_str(set);
    let mut end = string_len(whole);
    let mut open = true;
    while open && 0 < end {
        let mut last = end - 1;
        while string_byte_at(whole, last) >= 128 && string_byte_at(whole, last) < 192 {
            last = last - 1;
        }
        open = string_contains(drop, string_slice(whole, last, end));
        end = if open { last } else { end };
    }
    string_slice(whole, 0, end)
}
"#;

/// Every Unicode scalar in order.
const CHARS_SOURCE: &str = r#"
@id("MODULE.string_chars")
fn string_chars(text: borrow str) -> Vec<char>
{
    let mut chars = vec_with_capacity<char>(usize_from_i64(string_len_chars(string_from_str(text))));
    for c in text {
        chars = vec_push<char>(chars, c);
    }
    chars
}
"#;

/// An optional `-` and at least one digit of `radix`, in either case. The value
/// is built below zero, where the least `i64` has room.
const RADIX_SOURCE: &str = r#"
@id("MODULE.string_to_i64_radix")
fn string_to_i64_radix(text: borrow str, radix: i64) -> Option<i64>
    requires radix >= 2 && radix <= 36
{
    let least = -9223372036854775807 - 1;
    let near = least / radix;
    let mut negative = false;
    let mut digits = false;
    let mut valid = true;
    let mut made = 0;
    for c in text {
        let code = i64_from_char(c);
        if code == 45 && !digits && !negative {
            negative = true;
        } else {
            let digit = if code >= 48 && code <= 57 { code - 48 } else if code >= 65 && code <= 90 { code - 55 } else if code >= 97 && code <= 122 { code - 87 } else { 36 };
            digits = true;
            valid = valid && digit < radix && (made > near || made >= (least + digit) / radix);
            made = if valid { made * radix - digit } else { made };
        }
    }
    if !digits || !valid || made == least && !negative { None } else { Some(if negative { made } else { -made }) }
}
"#;

/// Name, the method that `method_calls` reads for it or `""`, and source.
pub(super) const FUNCTIONS: [Function; 5] = [
    ("string_trim_chars", "trim_chars", TRIM_CHARS_SOURCE),
    ("string_trim_start", "trim_start", TRIM_START_SOURCE),
    ("string_trim_end", "trim_end", TRIM_END_SOURCE),
    (CHARS, "chars", CHARS_SOURCE),
    ("string_to_i64_radix", "", RADIX_SOURCE),
];
