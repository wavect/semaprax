use semaprax::diagnostic::positions::{Position, PositionIndex, STRIDE};

#[test]
fn editor_positions_roundtrip() {
    for source in ["", "\r\n", "a\r\n🙂e\u{301}\tb\r𐐀\n", "\r\r\n\n"] {
        let idx = PositionIndex::new("e", source);
        for byte in 0..=source.len() {
            let Some(prefix) = source.get(..byte) else {
                assert!(idx.byte_to_position(byte).is_none());
                continue;
            };
            if prefix.ends_with('\r') && source[byte..].starts_with('\n') {
                assert!(idx.byte_to_position(byte).is_none());
                continue;
            }
            let normalized = prefix.replace("\r\n", "\n").replace('\r', "\n");
            let pos = Position {
                line: normalized.matches('\n').count(),
                character: normalized
                    .rsplit('\n')
                    .next()
                    .unwrap()
                    .encode_utf16()
                    .count(),
            };
            assert_eq!(idx.byte_to_position(byte), Some(pos));
            assert_eq!(idx.position_to_byte(pos), Some(byte));
        }
        assert!(idx.byte_to_position(usize::MAX).is_none());
        assert!(idx
            .position_to_byte(Position {
                line: 0,
                character: usize::MAX
            })
            .is_none());
        assert!(idx
            .position_to_byte(Position {
                line: usize::MAX,
                character: 0
            })
            .is_none());
    }
    assert!(PositionIndex::new("e", "😄")
        .position_to_byte(Position {
            line: 0,
            character: 1
        })
        .is_none());
}
#[test]
fn editor_positions_diagnostic() {
    let source = "module example;\n// 🪶\nfn broken( {";
    let d = semaprax::parse(source, "e.spx")
        .err()
        .unwrap()
        .at_path("e.spx");
    let idx = PositionIndex::new("e.spx", source);
    let span = d.span.unwrap();
    let range = idx.diagnostic_range(&d, idx.revision()).unwrap();
    assert_eq!(idx.position_to_byte(range.start), Some(span.start));
    assert_eq!(idx.position_to_byte(range.end), Some(span.end));
    assert!(idx
        .diagnostic_range(&d, PositionIndex::new("e.spx", "").revision())
        .is_none());
    assert!(idx
        .diagnostic_range(&d.at_path("other"), idx.revision())
        .is_none());
}
#[test]
fn editor_positions_dense() {
    let text = "a🚀e\u{301}".repeat(4096);
    let idx = PositionIndex::new("e", &text);
    for (byte, _) in text.char_indices().step_by(2) {
        let character = text[..byte].encode_utf16().count();
        let pos = Position { line: 0, character };
        assert_eq!(idx.byte_to_position(byte), Some(pos));
        assert_eq!(idx.position_to_byte(pos), Some(byte));
    }
    println!(
        "positions_metric bytes={} lookups=8192 stride={} heap={}",
        text.len(),
        STRIDE,
        idx.storage_bytes()
    );
}

// Reproduce the predecessor's allocations independently of the new index.
fn predecessor_storage(source: &str) -> usize {
    let mut lines: Vec<[usize; 3]> = Vec::new();
    let mut points: Vec<[usize; 2]> = Vec::new();
    let (mut start, mut first, mut units, mut count) = (0, 0, 0, 0);
    let mut chars = source.char_indices().peekable();
    while let Some((byte, c)) = chars.next() {
        if matches!(c, '\r' | '\n') {
            lines.push([start, byte, first]);
            start = byte + 1;
            if c == '\r' && chars.next_if(|&(_, n)| n == '\n').is_some() {
                start += 1;
            }
            first = points.len();
            units = 0;
            count = 0;
        } else {
            units += c.len_utf16();
            count += 1;
            if count == STRIDE {
                points.push([byte + c.len_utf8(), units]);
                count = 0;
            }
        }
    }
    lines.push([start, source.len(), first]);
    lines.capacity() * std::mem::size_of::<[usize; 3]>()
        + points.capacity() * std::mem::size_of::<[usize; 2]>()
}

#[test]
fn editor_positions_ascii_prefix_storage_and_oracle() {
    let ascii = "a".repeat(65_536);
    let mixed = format!("\nshort\r\n{ascii}\r{ascii}🙂{}\nend", "b🚀".repeat(512));
    for (name, source) in [("ascii", ascii.as_str()), ("mixed", mixed.as_str())] {
        let idx = PositionIndex::new("e", source);
        let old = predecessor_storage(source);
        let new = idx.storage_bytes();
        assert!(new * 4 < old, "{name}: old={old}, new={new}");
        println!(
            "positions_ascii_metric fixture={name} bytes={} old_heap={old} new_heap={new}",
            source.len()
        );
        for byte in (0..=source.len())
            .step_by(97)
            .chain(source.char_indices().map(|(i, _)| i).rev().take(32))
        {
            let Some(prefix) = source.get(..byte) else {
                assert!(idx.byte_to_position(byte).is_none());
                continue;
            };
            if prefix.ends_with('\r') && source[byte..].starts_with('\n') {
                assert!(idx.byte_to_position(byte).is_none());
                continue;
            }
            let normalized = prefix.replace("\r\n", "\n").replace('\r', "\n");
            let position = Position {
                line: normalized.matches('\n').count(),
                character: normalized
                    .rsplit('\n')
                    .next()
                    .unwrap()
                    .encode_utf16()
                    .count(),
            };
            assert_eq!(idx.byte_to_position(byte), Some(position));
            assert_eq!(idx.position_to_byte(position), Some(byte));
        }
        assert!(idx.byte_to_position(usize::MAX).is_none());
        assert!(idx
            .position_to_byte(Position {
                line: 0,
                character: usize::MAX
            })
            .is_none());
    }
}

#[test]
fn editor_positions_unicode_capacity_and_prefix_boundaries() {
    for source in ["🚀\n".repeat(4096), "a🚀e\u{301}".repeat(4096)] {
        let idx = PositionIndex::new("e", &source);
        assert!(idx.storage_bytes() <= predecessor_storage(&source));
    }
    for n in [0, 1, STRIDE - 1, STRIDE, STRIDE + 1, 2 * STRIDE] {
        let source = format!("{}💬{}é", "x".repeat(n), "z".repeat(STRIDE));
        let idx = PositionIndex::new("e", &source);
        assert!(idx.storage_bytes() <= predecessor_storage(&source));
        for byte in 0..=source.len() {
            let expected = source.get(..byte).map(|s| Position {
                line: 0,
                character: s.encode_utf16().count(),
            });
            assert_eq!(idx.byte_to_position(byte), expected);
            if let Some(pos) = expected {
                assert_eq!(idx.position_to_byte(pos), Some(byte));
            }
        }
        assert_eq!(
            idx.position_to_byte(Position {
                line: 0,
                character: n + 1
            }),
            None
        );
    }
}
