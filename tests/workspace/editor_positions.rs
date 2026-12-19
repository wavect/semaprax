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
