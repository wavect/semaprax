//! Scalar positions in borrowed UTF-8 text. A text loop visits each scalar
//! once and can stop at the requested position without collecting characters.

use super::split::Function;

pub(in crate::parser) const SCALAR_AT: &str = "string_scalar_at";
pub(in crate::parser) const BYTE_OFFSET: &str = "string_byte_offset";
pub(in crate::parser) const FIND_SCALAR: &str = "string_find_scalar";

pub(in crate::parser) const SUBSTRING: &str = "string_substring";
pub(in crate::parser) const CHAR_AT_OR: &str = "string_char_at_or";

const SCALAR_AT_SOURCE: &str = r#"
@id("MODULE.string_scalar_at")
fn string_scalar_at(text: borrow str, ordinal: i64) -> i64
{
    if ordinal < 0 {
        return -1;
    }
    let mut index = 0;
    for c in text {
        if index == ordinal {
            return i64_from_char(c);
        }
        index = index + 1;
    }
    -1
}
"#;

/// Each scalar occupies one to four bytes. The boundary just after the
/// last scalar is also an offset, including offset zero for empty text.
const BYTE_OFFSET_SOURCE: &str = r#"
@id("MODULE.string_byte_offset")
fn string_byte_offset(text: borrow str, ordinal: i64) -> i64
{
    if ordinal < 0 {
        return -1;
    }
    let mut index = 0;
    let mut offset = 0;
    for c in text {
        if index == ordinal {
            return offset;
        }
        let code = i64_from_char(c);
        let width = if code < 128 { 1 } else if code < 2048 { 2 } else if code < 65536 { 3 } else { 4 };
        offset = offset + width;
        index = index + 1;
    }
    if index == ordinal { offset } else { -1 }
}
"#;

const FIND_SCALAR_SOURCE: &str = r#"
@id("MODULE.string_find_scalar")
fn string_find_scalar(text: borrow str, needle: char, from: i64) -> i64
{
    if from < 0 {
        return -1;
    }
    let mut index = 0;
    for c in text {
        if index >= from && c == needle {
            return index;
        }
        index = index + 1;
    }
    -1
}
"#;

/// Clip both endpoints without arithmetic on the caller's indices. A
/// scalar takes at most four bytes. Only count when the end could be
/// the final boundary and the byte length alone cannot establish that.
const SUBSTRING_SOURCE: &str = r#"
@id("MODULE.string_substring")
fn string_substring(text: borrow str, start: i64, end: i64) -> string
{
    let size = str_len_bytes(text);
    if end <= 0 || start >= end || start >= size {
        return "";
    }
    let mut index = 0;
    let mut offset = 0;
    let suffix = end >= size || (end >= size / 4 && end >= string_len_chars(text));
    let mut first = 0;
    for c in text {
        if index == start {
            first = offset;
        }
        if index >= start && suffix {
            return string_slice(string_from_str(text), first, size);
        }
        if index == end {
            return string_slice(string_from_str(text), first, offset);
        }
        let code = i64_from_char(c);
        let width = if code < 128 { 1 } else if code < 2048 { 2 } else if code < 65536 { 3 } else { 4 };
        offset = offset + width;
        index = index + 1;
    }
    if index <= start { "" } else { string_slice(string_from_str(text), first, size) }
}
"#;

const CHAR_AT_OR_SOURCE: &str = r#"
@id("MODULE.string_char_at_or")
fn string_char_at_or(text: borrow str, ordinal: i64, fallback: borrow str) -> string
{
    if ordinal >= 0 {
        let mut index = 0;
        for c in text {
            if index == ordinal {
                return string_from_char(c);
            }
            index = index + 1;
        }
    }
    string_from_str(fallback)
}
"#;

pub(super) const FUNCTIONS: [Function; 5] = [
    (SCALAR_AT, "scalar_at", SCALAR_AT_SOURCE),
    (BYTE_OFFSET, "byte_offset", BYTE_OFFSET_SOURCE),
    (FIND_SCALAR, "find_scalar", FIND_SCALAR_SOURCE),
    (SUBSTRING, "substring", SUBSTRING_SOURCE),
    (CHAR_AT_OR, "char_at_or", CHAR_AT_OR_SOURCE),
];
