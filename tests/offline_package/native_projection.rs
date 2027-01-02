//! Compare the native package ledger on the same parsed, checked input.
use semaprax::{codegen, package_report_v2::projection_probe::Subject, parse};
use std::time::Instant;

fn tree(first: usize, count: usize) -> String {
    if count == 1 {
        let start = (first * 8) as u8;
        return i64::from_le_bytes(std::array::from_fn(|i| start.wrapping_add(i as u8)))
            .to_string();
    }
    let middle = first + count / 2;
    let left = tree(first, count / 2);
    let right = tree(middle, count / 2);
    format!("if word < {middle} {{ {left} }} else {{ {right} }}")
}

fn table(words: usize) -> String {
    let count = words * 8;
    let last = count - 1;
    let expected = last % 256;
    let body = tree(0, words);
    format!(
        r#"module vendor.math;
@id("vendor.math.asset_weights_len")
fn asset_weights_len() -> i64 {{ {count} }}
@id("vendor.math.asset_weights_words_0")
fn asset_weights_words_0(word: i64) -> i64 {{ {body} }}
@id("vendor.math.asset_weights_byte")
fn asset_weights_byte(index: i64) -> i64 {{
    if index < 0 || index >= {count} {{ -1 }} else {{
        let word = index / 8;
        let bits = asset_weights_words_0(word);
        i64_bit_and(i64_ushr(bits, index % 8 * 8), 255)
    }}
}}
@id("vendor.math.test_asset_weights")
fn test_asset_weights() -> i64 {{
    if asset_weights_len() == {count} && asset_weights_byte(-1) == -1 &&
        asset_weights_byte({count}) == -1 && asset_weights_byte(0) == 0 &&
        asset_weights_byte({last}) == {expected} {{ 0 }} else {{ 1 }}
}}
@id("vendor.math.main") fn main() -> i64 {{ 0 }}
"#
    )
}

#[test]
fn bounded_native_table_projection() {
    for words in [8, 16, 32, 64] {
        let program = parse(&table(words), std::path::Path::new("table.spx")).unwrap();
        let reference = codegen::emit_c(&program).unwrap();
        let subject = Subject::prepare(&program).unwrap();
        for staged in [false, true] {
            let start = Instant::now();
            let observation = subject.observe(&reference, usize::MAX, staged).unwrap();
            let micros = start.elapsed().as_micros();
            eprintln!(
                "{words} words, staged={staged}, {} C bytes, {micros} us, {observation:?}",
                reference.len()
            );
            if !observation.overflowed {
                assert!(observation.identical);
                assert_eq!(observation.c_bytes, Some(reference.len()));
            }
            if staged && words == 32 {
                assert!(observation.identical);
                let limit = observation.charged;
                assert!(subject.observe(&reference, limit, true).unwrap().identical);
                let under = subject.observe(&reference, limit - 1, true).unwrap();
                assert!(under.overflowed && under.c_bytes.is_none());
            }
        }
    }
}

#[test]
fn native_package_keeps_contract_labels_and_lazy_fault_order() {
    for source in [
        r#"module labeled;
@id("labeled.get") fn get(n: i64) -> i64 requires n >= 0 ensures result == n { n }
@id("labeled.main") fn main() -> i64 { get(42) }"#,
        r#"module lazy;
@id("lazy.get") fn get(n: i64) -> i64 { if n == 0 || 42 / n > 0 { 1 } else { 0 } }
@id("lazy.main") fn main() -> i64 { get(0) }"#,
    ] {
        let program = parse(source, std::path::Path::new("label.spx")).unwrap();
        let reference = codegen::emit_c(&program).unwrap();
        let subject = Subject::prepare(&program).unwrap();
        let observed = subject.observe(&reference, usize::MAX, true).unwrap();
        assert!(observed.identical, "{observed:?}");
    }
}

#[test]
fn package_still_requires_resolvable_hir_before_any_native_rewrite() {
    let source = r#"module owning;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 { 42 }
@id("app.main") fn main() -> i64 {
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
}"#;
    let program = parse(source, std::path::Path::new("owning.spx")).unwrap();
    // Standalone native emission can lower this closure. A package must
    // resolve the original subject before either target proof is considered.
    assert!(codegen::emit_c(&program).is_ok());
    let errors = Subject::prepare(&program)
        .err()
        .expect("unresolved owning closure");
    assert!(errors
        .iter()
        .any(|e| e.code == "SPX-H006" && e.message.contains("owning-capture")));
}
