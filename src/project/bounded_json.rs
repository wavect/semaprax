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

/// A JSON value already has valid string keys and UTF-8. Its only fallible
/// output is the bounded writer, including the format's optional final LF.
pub(super) fn render(mut value: Value, limit: usize, terminal_lf: bool) -> Option<String> {
    // Cargo feature unification can enable serde_json's insertion-order maps.
    value.sort_all_objects();
    let mut writer = BoundedWriter {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut writer, &value).ok()?;
    if terminal_lf {
        writer.write_all(b"\n").ok()?;
    }
    Some(String::from_utf8(writer.bytes).expect("serde_json emits UTF-8"))
}
