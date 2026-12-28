//! Numeric Functions v1: `i64_from_char`, also written `c as i64` (#3002).
use super::{checked_program, parity_cases};
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const SOURCE: &str = r#"module test.char_codes;
@id("chr.codes") fn codes() -> i64 {
    let ascii = i64_from_char('a') == 97 && i64_from_char('\0') == 0 && i64_from_char('Z') == 90;
    let wide = i64_from_char('é') == 233 && i64_from_char('\u{2603}') == 9731 && i64_from_char('\u{10ffff}') == 1114111;
    let back = char_from_i64(i64_from_char('ÿ')) == 'ÿ' && i64_from_char(char_from_u8(255u8)) == 255;
    if ascii && wide && back { 0 } else { 1 }
}
@id("chr.cast") fn cast() -> i64 {
    let c: char = 'a';
    let code: i64 = c as i64;
    code + i64_from_usize('b' as usize) + 'c' as i64 * 1000
}
@id("chr.shift") fn shift(code: i64) -> i64
    requires i64_from_char(char_from_i64(code)) >= 97
    ensures result == i64_from_char(char_from_i64(code)) - 32
{ i64_from_char(char_from_i64(code - 32)) }
@id("chr.upper") fn upper() -> i64 { shift(113) }
@id("chr.loop") fn looped() -> i64 {
    let mut total = 0;
    let mut code = 65;
    while code < 70 {
        total = total + i64_from_char(char_from_i64(code));
        code = code + 1;
        0
    }
    total
}
@id("chr.first") fn first() -> i64 { i64_from_char(char_from_i64(1 / 0)) }
@id("chr.surrogate") fn surrogate() -> i64 { i64_from_char(char_from_i64(55296)) }
@id("chr.contract") fn contract() -> i64 { shift(65) }
@id("app.main") fn main() -> i64 { codes() }
"#;

const CASES: &[(&str, &str)] = &[
    ("chr.codes", "ok|0"),
    ("chr.cast", "ok|99195"),
    ("chr.upper", "ok|81"),
    ("chr.loop", "ok|335"),
    ("chr.first", "semaprax.arithmetic.v1|4"),
    ("chr.surrogate", "semaprax.convert.v1|1"),
];

#[test]
fn a_char_gives_its_scalar_value_on_all_backends() {
    let program = checked_program(SOURCE);
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains("\"callee\":\"core.num.i64_from_char\""));
    let canonical = format::canonical(&program);
    assert!(!canonical.contains(" as "), "{canonical}");
    for explicit in [
        "let code: i64 = i64_from_char(c);",
        "i64_from_usize(usize_from_i64(i64_from_char('b')))",
        "i64_from_char('c') * 1000",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    parity_cases(SOURCE, CASES, true);
    let aggregate = SOURCE.replace(
        "module test.char_codes;",
        "module test.char_codes;\n@id(\"force.record\") record Force { @id(\"force.field\") value: i64, }",
    );
    parity_cases(&aggregate, CASES, false);
}

#[test]
fn scalar_value_misuse_has_stable_diagnostics() {
    super::assert_refusals(&[
        ("i64_from_char(1)", "SPX-T205"),
        ("i64_from_char(65u8)", "SPX-T205"),
        ("i64_from_char()", "SPX-T204"),
        ("i64_from_char('a', 'b')", "SPX-T204"),
        ("i64_from_char<char>('a')", "SPX-T225"),
    ]);
    let source = "module t; @id(\"a.name\") fn i64_from_char(value: char) -> i64 { 0 } @id(\"app.main\") fn main() -> i64 { 0 }";
    let program = parse(source, Path::new("reserved.spx")).unwrap();
    assert!(verify::verify(&program)
        .iter()
        .any(|d| d.code == "SPX-S113"));
    checked_program("module t; @id(\"app.main\") fn main() -> i64 { ('a' as u8) as i64 }");
    for cast in ["'a' as i32", "'a' as f64", "true as i64"] {
        let source =
            format!("module t; @id(\"app.main\") fn main() -> i64 {{ let value = {cast}; 0 }}");
        let error = parse(&source, Path::new("cast.spx")).unwrap_err();
        assert_eq!(error.code, "SPX-P106", "{cast}");
        assert!(
            error
                .help
                .as_deref()
                .unwrap_or_default()
                .contains("i64_from_char"),
            "{cast}: {:?}",
            error.help
        );
    }
}
