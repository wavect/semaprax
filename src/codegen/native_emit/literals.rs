//! Deterministic C literal escaping shared by native emitters.

use super::COutput;

pub(crate) fn c_string(value: &str) -> String {
    let mut escaped = crate::bounded_output::CappedString::new();
    write_c_string(&mut escaped, value.as_bytes());
    escaped.into_string()
}

pub(in crate::codegen) fn uncapped_c_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    write_c_string(&mut escaped, value.as_bytes());
    escaped
}

fn write_c_string(escaped: &mut impl COutput, bytes: &[u8]) {
    for byte in bytes {
        match *byte {
            b'\\' => escaped.push_str("\\\\"),
            b'"' => escaped.push_str("\\\""),
            b'\n' => escaped.push_str("\\n"),
            b'\r' => escaped.push_str("\\r"),
            b'\t' => escaped.push_str("\\t"),
            b'?' | 0x00..=0x1f | 0x7f..=0xff => {
                write!(escaped, "\\{byte:03o}").expect("writing to a string cannot fail");
            }
            value => escaped.push(char::from(value)),
        }
    }
}
