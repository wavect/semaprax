//! The shortest text of an `f64` (#3032): what `string_from_f64(x)`, `{}`,
//! `x.to_string()` and `str(x)` print. Each text here is Python's `repr`;
//! `scripts/check_f64_text.py` compares a million values with it.

use super::{printing, prints};
use semaprax::{format, parse, verify};
use std::path::Path;

/// A literal, and what `repr` prints for it.
const TEXTS: &[(&str, &str)] = &[
    ("0.1", "0.1"),
    ("0.5", "0.5"),
    ("2.0", "2.0"),
    ("0.0", "0.0"),
    ("-0.0", "-0.0"),
    ("-1234.5678", "-1234.5678"),
    ("100.0", "100.0"),
    ("1.0e15", "1000000000000000.0"),
    ("9007199254740993.0", "9007199254740992.0"),
    ("9999999999999998.0", "9999999999999998.0"),
    ("1.0e16", "1e+16"),
    ("1.0e20", "1e+20"),
    ("1.2345678901234568e17", "1.2345678901234568e+17"),
    ("0.0001", "0.0001"),
    ("0.00012345", "0.00012345"),
    ("0.00001", "1e-05"),
    ("1.0e-7", "1e-07"),
    ("0.3333333333333333", "0.3333333333333333"),
    ("5.0e-324", "5e-324"),
    ("2.2250738585072014e-308", "2.2250738585072014e-308"),
    ("2.225073858507201e-308", "2.225073858507201e-308"),
    ("1.7976931348623157e308", "1.7976931348623157e+308"),
    ("8.98846567431158e307", "8.98846567431158e+307"),
    ("9.5367431640625e-7", "9.5367431640625e-07"),
    ("1.0e22", "1e+22"),
    ("1.0e23", "1e+23"),
    ("9.0e-265", "9e-265"),
    ("123456789012345.67", "123456789012345.67"),
    ("4.35", "4.35"),
    ("0.000123456789012345678", "0.00012345678901234567"),
    ("5.0e-320", "5e-320"),
    ("4503599627370497.5", "4503599627370498.0"),
    ("1.9999999999999998", "1.9999999999999998"),
];

fn canonical(source: &str) -> String {
    let program = parse(source, Path::new("float_texts.spx")).unwrap();
    let found = verify::verify(&program);
    assert!(
        !found.iter().any(|item| item.severity.is_error()),
        "{found:?}"
    );
    format::canonical(&program)
}

#[test]
fn an_f64_prints_the_shortest_text_on_every_engine() {
    let body: String = TEXTS
        .iter()
        .map(|(literal, _)| format!("    println(string_from_f64({literal}));\n"))
        .collect();
    let lines: String = TEXTS.iter().map(|(_, text)| format!("{text}\n")).collect();
    prints(&printing(&(body + "    0")), 0, &lines);
}

/// What is printed reads back as the same value, by every spelling.
#[test]
fn a_printed_text_reads_back_as_the_same_value() {
    let same = "\n@id(\"p.same\")\nfn same(x: f64) -> string\n{\n    let text = string_from_f64(x);\n    \
         match string_to_f64(string_as_str(text)) { Some(y) => if y == x { \"=\" } else { \"!\" }, None => \"none\", }\n}\n";
    let body: String = TEXTS
        .iter()
        .map(|(literal, _)| format!("    out = out + same({literal});\n"))
        .collect();
    let source = printing(&format!(
        "    let mut out = \"\";\n{body}    println(out);\n    0"
    ));
    prints(
        &(source + same),
        0,
        &format!("{}\n", "=".repeat(TEXTS.len())),
    );
    let source = printing(
        "    let x = 1.5e-7;\n    let text = string_from_f64(x);\n    \
         println(\"{} {} {}\", f64(text) == x, float(\"1e+16\"), f64(\"2.5E3\"));\n    0",
    );
    super::default_prints(&source, 0, "true 1e+16 2500.0\n");
    // Literal parser arguments remain static str values. Bind owned text
    // for the standalone String profile, whose views use arena handles.
    let owned = source
        .replace(
            "let x = 1.5e-7;",
            "let x = 1.5e-7; let large = \"1e+16\"; let small = \"2.5E3\";",
        )
        .replace("float(\"1e+16\")", "float(large)")
        .replace("f64(\"2.5E3\")", "f64(small)");
    prints(&owned, 0, "true 1e+16 2500.0\n");
}

#[test]
fn every_spelling_without_decimals_prints_the_same_text() {
    let source = printing(
        "    let x = 0.1 + 0.2;\n    let nan = f64_sqrt(-1.0);\n    \
         println(string_from_f64(x) + \" \" + x.to_string() + \" \" + str(x));\n    \
         println(\"{} {x} {x:.6} {:>8}\", x, 2.5);\n    println(\"{} {}\", nan, -1.0 / 0.0);\n    0",
    );
    let text = canonical(&source);
    assert_eq!(text.matches("fn f64_shortest_text(").count(), 1, "{text}");
    let x = "0.30000000000000004";
    prints(
        &source,
        0,
        &format!("{x} {x} {x}\n{x} {x} 0.300000      2.5\nNaN -inf\n"),
    );
}

/// A field of a call, of a nested record and of a branch has its declared type
/// (#4078). The canonical text has the same graph.
#[test]
fn an_f64_field_of_a_result_prints_on_every_engine() {
    let records = "@id(\"p.spread\")\nrecord Spread {\n    @id(\"p.spread.low\")\n    low: f64,\n}\n\n\
         @id(\"p.pair\")\nrecord Pair {\n    @id(\"p.pair.spread\")\n    spread: Spread,\n}\n\n\
         @id(\"p.pair-of\")\nfn pair_of(low: f64) -> Pair\n{\n    Pair { spread: Spread { low: low } }\n}\n\n";
    let source = super::main_with(
        "process.stdout.write",
        records,
        "    println(\"{} {:.2}\", pair_of(-0.0).spread.low, pair_of(0.125).spread.low);\n    \
         let pair = pair_of(-2.5);\n    \
         println(\"{} {:.0} {:08.1}\", pair.spread.low, pair.spread.low, pair_of(-0.04).spread.low);\n    0",
    );
    let text = canonical(&source);
    let path = Path::new("float_texts.spx");
    let (first, again) = (parse(&source, path).unwrap(), parse(&text, path).unwrap());
    assert_eq!(format::canonical(&again), text);
    let graph = semaprax::graph::to_json(&again).unwrap();
    semaprax::graph::verify_json(&again, &graph).unwrap();
    assert_eq!(
        semaprax::graph::to_json(&first).unwrap(),
        graph,
        "the canonical text has another graph"
    );
    super::default_prints(&source, 0, "-0.0 0.12\n-2.5 -2 -00000.0\n");
}

/// A method alone brings the provided functions in, and `fmt` leaves them out.
#[test]
fn fmt_keeps_the_calls_that_print_an_f64() {
    let path = Path::new("float_texts.spx");
    let source = printing(
        "    let x = 0.5;\n    let y = 0.25;\n    println(x.to_string());\n    \
         println(\"{x} {y:.6}\");\n    0",
    );
    let short = semaprax::formatted(&source, path).unwrap();
    for kept in ["string_from_f64(x)", "{x} {y:.6}"] {
        assert!(short.contains(kept), "{kept}\n{short}");
    }
    assert!(!short.contains("_text("), "{short}");
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(canonical(&short), canonical(&source));
}
