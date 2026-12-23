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
    ];
    prints(
        &compared(&cases),
        0,
        &format!("{}\n", "=".repeat(cases.len())),
    );
}

#[test]
fn another_text_is_none_on_every_engine() {
    let long = format!("0.{}7", "0".repeat(54));
    let refused = [
        "",
        "-",
        ".5",
        "5.",
        "1.2.3",
        "1e5",
        " 1",
        "+1",
        "--1",
        "1.-5",
        "1.é",
        "NaN",
        "9223372036854775808",
        &long,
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
