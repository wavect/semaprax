//! A traversal's implicit Some receiver can keep its byte in a local (#3089).
use super::{default_fails, default_prints, main_package, ARITHMETIC};

const SCAN: &str = r#"module app.scan;

@id("app.scan_bytes")
fn scan(text: borrow str) -> i64
{
    let view = str_as_bytes(text);
    let mut total = 0;
    for byte in view {
        total = total + i64_from_u8(byte);
        0
    }
    total
}

@id("app.main")
fn main() -> i64
{
    let text = string_concat("A", "é");
    let empty = "";
    scan(string_as_str(text)) + scan(string_as_str(empty))
}
"#;

#[test]
fn traversal_keeps_the_checked_read_and_traps_on_an_impossible_none() {
    use wasmparser::Operator::*;
    let bytes = main_package(SCAN, |web| std::fs::read(web.join("app.wasm")).unwrap());
    wasmparser::Validator::new().validate_all(&bytes).unwrap();
    let mut scans = 0;
    for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
        let wasmparser::Payload::CodeSectionEntry(body) = payload.unwrap() else {
            continue;
        };
        let ops = body
            .get_operators_reader()
            .unwrap()
            .into_iter()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        // The loop compares the index to the open span before loading. A
        // short span still goes through the checked fallback call.
        for (start, window) in ops.windows(8).enumerate() {
            if !matches!(
                window,
                [
                    I64LtU,
                    If { .. },
                    LocalGet { .. },
                    LocalGet { .. },
                    I32WrapI64,
                    I32Add,
                    I32Load8U { .. },
                    Else
                ]
            ) {
                continue;
            }
            let tail = &ops[start + 8..];
            let end = tail
                .windows(3)
                .position(|w| matches!(w, [Else, Unreachable, End]))
                .expect("missing traversal None trap");
            let receiver = &tail[..end];
            assert!(receiver.iter().any(|op| matches!(op, Call { .. })));
            assert!(!receiver
                .iter()
                .any(|op| matches!(op, I32Store8 { .. } | I32Load8U { .. })));
            assert!(receiver.windows(6).any(|w| matches!(
                w,
                [
                    I32GeS,
                    If { .. },
                    LocalGet { .. },
                    I32Const { value: 255 },
                    I32And,
                    LocalSet { .. }
                ]
            )));
            scans += 1;
        }
    }
    assert_eq!(scans, 1);
}

#[test]
fn traversal_reads_utf8_bytes_and_preserves_checked_addition() {
    default_prints(SCAN, 65 + 195 + 169, "");
    let overflow = SCAN.replace("total = 0;", "total = 9223372036854775807;");
    default_fails(&overflow, ARITHMETIC, "semaprax.arithmetic.v1 1");
}

#[test]
fn traversal_still_refuses_a_mutable_view() {
    let source = SCAN.replace("let view =", "let mut view =");
    let errors = semaprax::check(&source, "mutable.spx").unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-T284"),
        "{errors:?}"
    );
}
