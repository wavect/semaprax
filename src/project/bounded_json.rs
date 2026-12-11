//! Canonical compact JSON for Project wire formats with an exact byte limit.

use std::io::{self, Write};

use serde_json::Value;

struct BoundedWriter {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for BoundedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.bytes.len() {
            return Err(io::Error::other("JSON output exceeds its byte limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct ByteCount {
    bytes: usize,
    limit: usize,
}

impl Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.bytes {
            return Err(io::Error::other("JSON output exceeds its byte limit"));
        }
        self.bytes += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Count compact JSON bytes, reserving room for a final LF when requested.
/// Object key order affects the wire bytes but never their length.
pub(super) fn serialized_len<T: serde::Serialize + ?Sized>(
    value: &T,
    limit: usize,
    terminal_lf: bool,
) -> Option<usize> {
    let bytes = usize::from(terminal_lf);
    if bytes > limit {
        return None;
    }
    let mut count = ByteCount { bytes, limit };
    serde_json::to_writer(&mut count, value).ok()?;
    Some(count.bytes)
}

/// A JSON value already has valid string keys and UTF-8. Its only fallible
/// output is the bounded writer, including the format's optional final LF.
pub(super) fn render(mut value: Value, limit: usize, terminal_lf: bool) -> Option<String> {
    render_mut(&mut value, limit, terminal_lf)
}

/// Sort a retained document's keys in place and render its canonical bytes.
pub(super) fn render_mut(value: &mut Value, limit: usize, terminal_lf: bool) -> Option<String> {
    // Cargo feature unification can enable serde_json's insertion-order maps.
    value.sort_all_objects();
    let mut writer = BoundedWriter {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut writer, value).ok()?;
    if terminal_lf {
        writer.write_all(b"\n").ok()?;
    }
    Some(String::from_utf8(writer.bytes).expect("serde_json emits UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::{render, serialized_len};
    use serde_json::json;

    #[test]
    fn counted_bytes_match_compact_output_at_the_limit_with_and_without_lf() {
        let value = json!({"z": [{"b": "é\n", "a": "\"\\"}], "a": null});
        for terminal_lf in [false, true] {
            let bytes = render(value.clone(), usize::MAX, terminal_lf)
                .unwrap()
                .len();
            assert_eq!(serialized_len(&value, bytes, terminal_lf), Some(bytes));
            assert_eq!(serialized_len(&value, bytes - 1, terminal_lf), None);
            assert_eq!(serialized_len(&value, 0, terminal_lf), None);
        }
        assert_eq!(serialized_len("é\n", 7, true), Some(7));
    }
}
