//! Canonical compact JSON for Project wire formats with an exact byte limit.

use std::io::{self, Write};

use serde_json::Value;

struct BoundedWriter<W> {
    output: W,
    remaining: usize,
}

impl<W: Write> Write for BoundedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::Error::other("JSON output exceeds its byte limit"));
        }
        let written = self.output.write(bytes)?;
        self.remaining -= written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

struct Compare<'a, F> {
    remaining: Option<&'a [u8]>,
    observe: F,
}

impl<F: FnMut(&[u8])> Write for Compare<'_, F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.remaining = self.remaining.and_then(|rest| rest.strip_prefix(bytes));
        (self.observe)(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Compare compact serde bytes in their emitted order while observing the full
/// output, even after a mismatch.
pub(super) fn compare_serialized<T: serde::Serialize + ?Sized>(
    value: &T,
    expected: &[u8],
    observe: impl FnMut(&[u8]),
) -> io::Result<bool> {
    let compared = Compare {
        remaining: Some(expected),
        observe,
    };
    // Coalesce small serde writes before comparison and digest work.
    let mut output = io::BufWriter::with_capacity(expected.len().min(4096), compared);
    serde_json::to_writer(&mut output, value)?;
    output.flush()?;
    Ok(output.get_ref().remaining == Some(&[]))
}

/// Count compact JSON bytes, reserving room for a final LF when requested.
/// Object key order affects the wire bytes but never their length.
pub(super) fn serialized_len<T: serde::Serialize + ?Sized>(
    value: &T,
    limit: usize,
    terminal_lf: bool,
) -> Option<usize> {
    let mut count = BoundedWriter {
        output: io::sink(),
        remaining: limit.checked_sub(usize::from(terminal_lf))?,
    };
    serde_json::to_writer(&mut count, value).ok()?;
    Some(limit - count.remaining)
}

/// A JSON value already has valid string keys and UTF-8. Its only fallible
/// output is the bounded writer, including the format's optional final LF.
pub(super) fn render(mut value: Value, limit: usize, terminal_lf: bool) -> Option<String> {
    render_mut(&mut value, limit, terminal_lf)
}

/// Sort a retained document's keys in place and render its canonical bytes.
pub(super) fn render_mut(value: &mut Value, limit: usize, terminal_lf: bool) -> Option<String> {
    let bytes = write_canonical(value, limit, terminal_lf, Vec::new())?;
    Some(String::from_utf8(bytes).expect("serde_json emits UTF-8"))
}

/// A byte mismatch still consumes the complete output allowance so a later
/// capacity refusal has the same precedence as when rendering into a buffer.
pub(super) fn matches(
    value: &mut Value,
    expected: &[u8],
    limit: usize,
    terminal_lf: bool,
) -> Option<bool> {
    let compared = write_canonical(
        value,
        limit,
        terminal_lf,
        Compare {
            remaining: Some(expected),
            observe: |_: &[u8]| {},
        },
    )?;
    Some(compared.remaining == Some(&[]))
}

fn write_canonical<W: Write>(
    value: &mut Value,
    limit: usize,
    terminal_lf: bool,
    output: W,
) -> Option<W> {
    // Cargo feature unification can enable serde_json's insertion-order maps.
    value.sort_all_objects();
    let mut writer = BoundedWriter {
        output,
        remaining: limit,
    };
    serde_json::to_writer(&mut writer, value).ok()?;
    if terminal_lf {
        writer.write_all(b"\n").ok()?;
    }
    Some(writer.output)
}

#[cfg(test)]
mod tests {
    use super::{compare_serialized, matches, render, serialized_len};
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

    #[test]
    fn canonical_comparison_checks_the_whole_limit_even_after_an_early_mismatch() {
        let mut value = json!({"z": ["é", 2], "a": true});
        for lf in [false, true] {
            let wire = render(value.clone(), usize::MAX, lf).unwrap();
            let exact = wire.len();
            assert_eq!(matches(&mut value, wire.as_bytes(), exact, lf), Some(true));
            for other in [
                &b"!"[..],
                &wire.as_bytes()[..exact - 1],
                &[wire.as_bytes(), b"x"].concat(),
            ] {
                assert_eq!(matches(&mut value, other, exact, lf), Some(false));
                assert_eq!(matches(&mut value, other, exact - 1, lf), None);
            }
        }
    }

    #[test]
    fn compact_comparison_observes_every_byte_even_after_a_mismatch() {
        let value = json!({"order": ["é", "\n\"\\"]});
        let wire = serde_json::to_vec(&value).unwrap();
        let mut longer = wire.clone();
        longer.push(b'!');
        for (expected, matched) in [
            (wire.as_slice(), true),
            (&b"!"[..], false),
            (&wire[..wire.len() - 1], false),
            (longer.as_slice(), false),
        ] {
            let mut observed = Vec::new();
            let actual = compare_serialized(&value, expected, |bytes| {
                observed.extend_from_slice(bytes);
            })
            .unwrap();
            assert_eq!(actual, matched);
            assert_eq!(observed, wire);
        }
    }
}
