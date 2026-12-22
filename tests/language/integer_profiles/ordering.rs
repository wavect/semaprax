//! Numeric Functions v1: `i64_min`, `i64_max` and checked `i64_abs`.
use super::{checked_program, parity_cases};
use semaprax::{graph, parse, verify};
use std::path::Path;

/// `i64_min()` and `i64_max()` are the nullary names `std.num` publishes. They
/// keep their meaning beside the compiler functions of two operands.
const SOURCE: &str = r#"module test.ordering;
@id("ord.low") fn i64_min() -> i64 { -9223372036854775808 }
@id("ord.high") fn i64_max() -> i64 { 9223372036854775807 }
@id("ord.order") fn order() -> i64 {
    let low = i64_min();
    let high = i64_max();
    let least = i64_min(3, 5) == 3 && i64_min(5, 3) == 3 && i64_min(-3, 2) == -3 && i64_min(4, 4) == 4 && i64_min(low, high) == low && i64_min(high, low) == low && i64_min(-1, 0) == -1;
    let most = i64_max(3, 5) == 5 && i64_max(5, 3) == 5 && i64_max(-3, 2) == 2 && i64_max(4, 4) == 4 && i64_max(low, high) == high && i64_max(high, low) == high && i64_max(-1, 0) == 0;
    if least && most { 0 } else { 1 }
}
@id("ord.magnitude") fn magnitude() -> i64 {
    let high = i64_max();
    let small = i64_abs(0) == 0 && i64_abs(7) == 7 && i64_abs(-7) == 7 && i64_abs(-1) == 1;
    let edge = i64_abs(high) == high && i64_abs(-high) == high && i64_abs(i64_min() + 1) == high;
    if small && edge { 0 } else { 1 }
}
@id("ord.nested") fn nested() -> i64 {
    i64_max(i64_min(9, i64_abs(-4)), i64_min(i64_abs(i64_max(-6, -8)), 5)) * 10 + i64_abs(i64_min(2, -3))
}
@id("ord.loop") fn looped() -> i64 {
    let mut total = 0;
    let mut step = -5;
    while i64_abs(step) <= 5 {
        total = total + i64_min(i64_abs(step), 3);
        step = step + 1;
        0
    }
    total
}
@id("ord.clamp") fn clamp(value: i64) -> i64
    requires i64_abs(value) <= 1000
    ensures result == i64_min(i64_max(value, 0), 100)
{ i64_max(0, i64_min(100, value)) }
@id("ord.clamped") fn clamped() -> i64 { clamp(250) * 1000 + clamp(-3) + clamp(42) }
@id("ord.abs_minimum") fn abs_minimum() -> i64 { i64_abs(i64_min()) }
@id("ord.neg_minimum") fn neg_minimum() -> i64 { -i64_min() }
@id("ord.contract_minimum") fn contract_minimum() -> i64 { clamp(i64_min()) }
@id("ord.lazy") fn lazy() -> i64 { if false && i64_abs(i64_min()) == 0 { 1 } else { 0 } }
@id("ord.abs_first") fn abs_first() -> i64 { i64_min(i64_abs(i64_min()), 1 / 0) }
@id("ord.operand_first") fn operand_first() -> i64 { i64_max(1 / 0, i64_abs(i64_min())) }
@id("app.main") fn main() -> i64 { order() + magnitude() }
"#;

/// The status unary negation selects for the same value.
const NEGATION_OVERFLOW: &str = "semaprax.arithmetic.v1|8";
const CASES: &[(&str, &str)] = &[
    ("ord.order", "ok|0"),
    ("ord.magnitude", "ok|0"),
    ("ord.nested", "ok|53"),
    ("ord.loop", "ok|24"),
    ("ord.clamped", "ok|100042"),
    ("ord.abs_minimum", NEGATION_OVERFLOW),
    ("ord.neg_minimum", NEGATION_OVERFLOW),
    ("ord.contract_minimum", NEGATION_OVERFLOW),
    ("ord.lazy", "ok|0"),
    ("ord.abs_first", NEGATION_OVERFLOW),
    ("ord.operand_first", "semaprax.arithmetic.v1|4"),
];

#[test]
fn ordering_and_magnitude_agree_on_all_backends() {
    let graph = graph::to_json(&checked_program(SOURCE)).unwrap();
    for name in ["min", "max", "abs"] {
        assert!(graph.contains(&format!("\"callee\":\"core.num.i64_{name}\"")));
    }
    assert!(graph.contains("\"callee\":\"ord.low\""));
    parity_cases(SOURCE, CASES, true);
    let aggregate = SOURCE.replace(
        "module test.ordering;",
        "module test.ordering;\n@id(\"force.record\") record Force { @id(\"force.field\") value: i64, }",
    );
    parity_cases(&aggregate, CASES, false);
}

#[test]
fn a_failed_magnitude_finalizes_an_unrelated_live_owner() {
    let source = r#"module test.ordering_owned;
@id("ord.live") fn live() -> i64 {
    let live = bytes_zeroed(4usize);
    let size = i64_abs(-9223372036854775808);
    size + i64_from_usize(byte_len(bytes_as_slice(live)))
}
@id("app.main") fn main() -> i64 { live() }
"#;
    parity_cases(source, &[("ord.live", NEGATION_OVERFLOW)], false);
}

#[test]
fn ordering_misuse_has_stable_diagnostics() {
    super::assert_refusals(&[
        ("i64_min(1)", "SPX-T204"),
        ("i64_max(1, 2, 3)", "SPX-T204"),
        ("i64_abs()", "SPX-T204"),
        ("i64_abs(1, 2)", "SPX-T204"),
        ("i64_min(1, 2usize)", "SPX-T205"),
        ("i64_abs(1.0)", "SPX-T205"),
        ("i64_max<i64>(1, 2)", "SPX-T225"),
        ("i64_min()", "SPX-T203"),
        ("i64_max()", "SPX-T203"),
    ]);
    for (declaration, refused) in [
        ("fn i64_min(a: i64, b: i64) -> i64 { a }", true),
        ("fn i64_max(a: i64) -> i64 { a }", true),
        ("fn i64_abs(value: i64) -> i64 { value }", true),
        ("fn i64_abs() -> i64 { 0 }", true),
        ("fn i64_min() -> i64 { 0 }", false),
        ("fn i64_max() -> i64 { 0 }", false),
    ] {
        let source = format!(
            "module t; @id(\"a.name\") {declaration} @id(\"app.main\") fn main() -> i64 {{ 0 }}"
        );
        let program = parse(&source, Path::new("reserved.spx")).unwrap();
        let reserved = verify::verify(&program)
            .iter()
            .any(|d| d.code == "SPX-S113");
        assert_eq!(reserved, refused, "{declaration}");
    }
}
