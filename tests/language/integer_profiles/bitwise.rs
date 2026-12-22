//! Numeric Functions v1: bitwise `i64` functions agree on every backend.
use super::{checked_program, parity_cases};
use semaprax::graph;

const SOURCE: &str = r#"module test.bitwise;
@id("bit.logic") fn logic() -> i64 {
    let ordinary = i64_bit_and(12, 10) == 8 && i64_bit_or(12, 10) == 14 && i64_bit_xor(12, 10) == 6 && i64_bit_not(0) == -1 && i64_bit_not(5) == -6;
    let low = -9223372036854775808;
    let high = 9223372036854775807;
    let extremes = i64_bit_and(low, -1) == low && i64_bit_and(low, high) == 0 && i64_bit_or(low, high) == -1 && i64_bit_xor(low, -1) == high && i64_bit_not(low) == high && i64_bit_not(-1) == 0 && i64_bit_xor(-1, -1) == 0;
    if ordinary && extremes { 0 } else { 1 }
}
@id("bit.shifts") fn shifts() -> i64 {
    let low = -9223372036854775808;
    let high = 9223372036854775807;
    let zero = i64_shl(low, 0) == low && i64_shr(low, 0) == low && i64_ushr(low, 0) == low && i64_ushr(-1, 0) == -1 && i64_shl(7, 0) == 7;
    let left = i64_shl(1, 62) == 4611686018427387904 && i64_shl(1, 63) == low && i64_shl(-1, 63) == low && i64_shl(low, 1) == 0 && i64_shl(high, 1) == -2 && i64_shl(3, 63) == low;
    let arithmetic = i64_shr(low, 63) == -1 && i64_shr(-1, 63) == -1 && i64_shr(high, 63) == 0 && i64_shr(-5, 1) == -3 && i64_shr(5, 1) == 2 && i64_shr(low, 1) == -4611686018427387904;
    let logical = i64_ushr(low, 63) == 1 && i64_ushr(-1, 63) == 1 && i64_ushr(-1, 1) == high && i64_ushr(high, 63) == 0 && i64_ushr(-5, 1) == 9223372036854775805 && i64_ushr(-1, 32) == 4294967295;
    if zero && left && arithmetic && logical { 0 } else { 1 }
}
@id("bit.crc") fn crc() -> i64 {
    let mut crc = 4294967295;
    let mut step = 0;
    while step < 72 {
        crc = if step % 8 == 0 { i64_bit_xor(crc, 49 + step / 8) } else { crc };
        crc = i64_bit_xor(i64_ushr(crc, 1), i64_bit_and(3988292384, 0 - i64_bit_and(crc, 1)));
        step = step + 1;
        0
    }
    i64_bit_xor(crc, 4294967295)
}
@id("bit.contract") fn contract(value: i64) -> i64
    requires i64_bit_and(value, 7) == 0
    ensures i64_shl(result, 3) == value
{ i64_shr(value, 3) }
@id("bit.contracted") fn contracted() -> i64 { contract(-64) }
@id("bit.shl64") fn shl64() -> i64 { i64_shl(1, 64) }
@id("bit.shl_negative") fn shl_negative() -> i64 { i64_shl(1, -1) }
@id("bit.shr64") fn shr64() -> i64 { i64_shr(1, 64) }
@id("bit.shr_negative") fn shr_negative() -> i64 { i64_shr(1, -1) }
@id("bit.ushr64") fn ushr64() -> i64 { i64_ushr(1, 64) }
@id("bit.ushr_minimum") fn ushr_minimum() -> i64 { i64_ushr(1, -9223372036854775808) }
@id("bit.wide_count") fn wide_count() -> i64 { i64_shl(1, 4294967296) }
@id("bit.lazy") fn lazy() -> i64 { if false && i64_shl(1, 64) == 0 { 1 } else { 0 } }
@id("bit.count_first") fn count_first() -> i64 { i64_bit_or(i64_shl(1, 64), 1 / 0) }
@id("bit.operand_first") fn operand_first() -> i64 { i64_shl(1 / 0, 64) }
@id("app.main") fn main() -> i64 { logic() + shifts() }
"#;

const OUT_OF_RANGE: &str = "semaprax.convert.v1|1";
const CASES: &[(&str, &str)] = &[
    ("bit.logic", "ok|0"),
    ("bit.shifts", "ok|0"),
    // The published CRC-32 check value of "123456789", 0xCBF43926.
    ("bit.crc", "ok|3421780262"),
    ("bit.contracted", "ok|-8"),
    ("bit.shl64", OUT_OF_RANGE),
    ("bit.shl_negative", OUT_OF_RANGE),
    ("bit.shr64", OUT_OF_RANGE),
    ("bit.shr_negative", OUT_OF_RANGE),
    ("bit.ushr64", OUT_OF_RANGE),
    ("bit.ushr_minimum", OUT_OF_RANGE),
    ("bit.wide_count", OUT_OF_RANGE),
    ("bit.lazy", "ok|0"),
    ("bit.count_first", OUT_OF_RANGE),
    ("bit.operand_first", "semaprax.arithmetic.v1|4"),
];

#[test]
fn bitwise_functions_agree_on_all_backends() {
    let graph = graph::to_json(&checked_program(SOURCE)).unwrap();
    for name in [
        "bit_and", "bit_or", "bit_xor", "bit_not", "shl", "shr", "ushr",
    ] {
        assert!(graph.contains(&format!("\"callee\":\"core.num.i64_{name}\"")));
    }
    parity_cases(SOURCE, CASES, true);
    let aggregate = SOURCE.replace(
        "module test.bitwise;",
        "module test.bitwise;\n@id(\"force.record\") record Force { @id(\"force.field\") value: i64, }",
    );
    parity_cases(&aggregate, CASES, false);
}

#[test]
fn a_failed_shift_finalizes_an_unrelated_live_owner() {
    let source = r#"module test.bitwise_owned;
@id("bit.live") fn live() -> i64 {
    let live = bytes_zeroed(4usize);
    let shifted = i64_shl(1, 64);
    shifted + i64_from_usize(byte_len(bytes_as_slice(live)))
}
@id("app.main") fn main() -> i64 { live() }
"#;
    parity_cases(source, &[("bit.live", OUT_OF_RANGE)], false);
}

#[test]
fn bitwise_misuse_has_stable_diagnostics() {
    super::assert_refusals(&[
        ("i64_bit_and(1)", "SPX-T204"),
        ("i64_bit_not(1, 2)", "SPX-T204"),
        ("i64_bit_or(1, 2u8)", "SPX-T205"),
        ("i64_shl(1, 2usize)", "SPX-T205"),
        ("i64_shr(1.0, 2)", "SPX-T205"),
        ("i64_ushr<i64>(1, 2)", "SPX-T225"),
    ]);
    let ast = semaprax::parse(
        "module t; @id(\"a.shl\") fn i64_shl(value:i64,count:i64)->i64 { value } @id(\"app.main\") fn main()->i64 { 0 }",
        std::path::Path::new("reserved.spx"),
    )
    .unwrap();
    assert!(semaprax::verify::verify(&ast)
        .iter()
        .any(|d| d.code == "SPX-S113"));
}
