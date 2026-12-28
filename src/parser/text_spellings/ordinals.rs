//! Scalar positions in borrowed UTF-8 text. A text loop visits each scalar
//! once and can stop at the requested position without collecting characters.

use super::split::Function;

pub(in crate::parser) const SCALAR_AT: &str = "string_scalar_at";
pub(in crate::parser) const BYTE_OFFSET: &str = "string_byte_offset";
pub(in crate::parser) const FIND_SCALAR: &str = "string_find_scalar";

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

pub(super) const FUNCTIONS: [Function; 3] = [
    (SCALAR_AT, "scalar_at", SCALAR_AT_SOURCE),
    (BYTE_OFFSET, "byte_offset", BYTE_OFFSET_SOURCE),
    (FIND_SCALAR, "find_scalar", FIND_SCALAR_SOURCE),
];
