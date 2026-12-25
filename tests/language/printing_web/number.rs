//! `string_to_f64` (#3019): a provided function like `string_split`. It gives
//! the nearest `f64`, as a literal does, on every engine.

use super::{printing, prints};
use semaprax::{format, parse, verify};
use std::path::Path;

const SAME: &str = "\n@id(\"p.same\")\nfn same(text: borrow str, want: f64) -> string\n{\n    \
     match string_to_f64(text) { Some(x) => if x == want { \"=\" } else { \"!\" }, None => \"none\", }\n}\n";

/// `main` prints one mark for each text beside the literal it must equal.
fn compared(cases: &[(&str, &str)]) -> String {
    let mut body = String::from("    let mut out = \"\";\n");
    for (index, (text, literal)) in cases.iter().enumerate() {
        body.push_str(&format!(
            "    let t{index} = \"{text}\";\n    out = out + same(string_as_str(t{index}), {literal});\n"
        ));
    }
    printing(&(body + "    println(out);\n    0")) + SAME
}

#[test]
fn text_reads_as_the_nearest_f64_on_every_engine() {
    let small = format!("0.{}1", "0".repeat(59));
    let large = format!("1{}e-90", "0".repeat(90));
    let half = "1.00000000000000011102230246251565404236316680908203125";
    let above = format!("{half}{}1", "0".repeat(60));
    let cases = [
        ("0", "0.0"),
        ("-2.25", "-2.25"),
        ("007.50", "7.5"),
        ("19.99", "19.99"),
        ("0.30000000000000004", "0.30000000000000004"),
        ("3.141592653589793", "3.141592653589793"),
        // Halfway cases: the even neighbour, and the upper one just above.
        ("9007199254740993", "9007199254740992.0"),
        ("9007199254740993.0000000001", "9007199254740994.0"),
        ("4503599627370497.5", "4503599627370498.0"),
        ("18014398509481987", "18014398509481988.0"),
        ("9223372036854775807", "9223372036854775808.0"),
        (
            "0.999999999999999999999999999999999999999999999999999999",
            "1.0",
        ),
        // Exponents, and more digits than an `i64` holds.
        ("1e+16", "1.0e16"),
        ("1E-5", "0.00001"),
        ("2.5e3", "2500.0"),
        ("-0.0012e3", "-1.2"),
        ("9223372036854775808", "9223372036854775808.0"),
        (small.as_str(), "1.0e-60"),
        (large.as_str(), "1.0"),
        // The ends of the range, and the halves below the least and the largest.
        ("1.7976931348623157e308", "1.7976931348623157e308"),
        ("1.7976931348623158e308", "1.7976931348623157e308"),
        ("1.7976931348623159e308", "1.0 / 0.0"),
        ("-1e400", "-1.0 / 0.0"),
        ("2.2250738585072011e-308", "2.225073858507201e-308"),
        ("5e-324", "5.0e-324"),
        ("2.4703282292062328e-324", "5.0e-324"),
        ("2.4703282292062327e-324", "0.0"),
        ("1e-99999999999999999999", "0.0"),
        // Halfway behind the eighteenth digit, and just above.
        (half, "1.0"),
        (above.as_str(), "1.0000000000000002"),
    ];
    prints(
        &compared(&cases),
        0,
        &format!("{}\n", "=".repeat(cases.len())),
    );
}

#[test]
fn another_text_is_none_on_every_engine() {
    let refused = [
        "", "-", ".5", "5.", "1.2.3", "1.e5", "1e", "1e+", "e5", "1e5.0", "1e 5", " 1", "1_000",
        "0x10", "inf", "-inf", "+1", "--1", "1.-5", "1.é", "NaN",
    ];
    let cases: Vec<_> = refused.iter().map(|text| (*text, "0.0")).collect();
    prints(
        &compared(&cases),
        0,
        &format!("{}\n", "none".repeat(cases.len())),
    );
}

#[test]
fn fmt_writes_the_function_once_and_a_literal_is_lent() {
    let source = printing(
        "    let x: f64 = match string_to_f64(\"1.25\") { Some(n) => n, None => 0.0, };\n    \
         println(string_from_f64(x));\n    0",
    );
    let program = parse(&source, Path::new("number.spx")).unwrap();
    let found = verify::verify(&program);
    assert!(
        !found.iter().any(|item| item.severity.is_error()),
        "{found:?}"
    );
    let text = format::canonical(&program);
    assert_eq!(text.matches("fn string_to_f64(").count(), 1, "{text}");
}
