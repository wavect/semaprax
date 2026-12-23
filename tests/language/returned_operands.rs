//! `return` before `-`, `!`, `~` and `(` leaves the function wherever a
//! statement may stand. Without the keyword's meaning, `return -1` reads as a
//! subtraction and `return (a, b)` as a call.

use std::path::Path;

use semaprax::{format, graph, parse, verify};

/// Name, result type, returned value, value at the end of the function, and the
/// expected value for `x = 6`, `flag = true`.
const VALUES: &[(&str, &str, &str, &str, &str)] = &[
    ("literal", "i64", "-1", "3", "-1"),
    ("negated", "i64", "-x", "3", "-6"),
    ("group", "i64", "-(x + 1)", "3", "-7"),
    ("not", "bool", "!flag", "true", "false"),
    ("bits", "i64", "~x", "3", "-7"),
    ("tuple", "(i64, i64)", "(x, 2)", "(0, 0)", "(6, 2)"),
    ("product", "i64", "(x + 1) * 2", "3", "14"),
];

/// Name and body, where `V` is the returned and `D` the final value.
const PLACES: &[(&str, &str)] = &[
    ("if_plain", "if flag { return V; } D"),
    ("if_last", "if flag { return V; } return D;"),
    ("else_if", "if x == 5 { return D; } else if flag { return V; } else { return D; }"),
    ("match_arm", "match flag { true => { return V; }, _ => 0, }; D"),
    ("loop_if", "for i in 0..2 { if i == 1 { return V; } } D"),
    ("loop_if_ended", "let mut n = 0; for i in 0..2 { if i == 1 { return V; }; n = n + 1; 0 } D"),
    ("loop_else_if", "let mut n = 0; for i in 0..3 { if i == 0 { n += 1; } else if i == 2 { return V; } else { n += 2; } } D"),
    ("loop_match", "for i in 0..2 { match i { 1 => { return V; }, _ => 0, }; } D"),
    ("loop_direct", "while flag { return V; } D"),
    ("loop_nested", "for i in 0..2 { for j in 0..2 { if i + j == 2 { return V; } } } D"),
    ("loop_break", "for i in 0..9 { if i == 1 { return V; } if i == 3 { break; } } D"),
    ("after_loop", "for i in 0..9 { if i == 3 { break; } } if flag { return V; } D"),
];

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("returns.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

/// Every value in every place, and a `main` that counts the right results.
fn source() -> String {
    let mut text = String::from("module test.returns;\n");
    let mut checks = String::new();
    for (value, ty, returned, last, expected) in VALUES {
        for (place, body) in PLACES {
            let name = format!("{place}_{value}");
            let body = body.replace('V', returned).replace('D', last);
            text.push_str(&format!(
                "@id(\"returns.{name}\")\nfn {name}(x: i64, flag: bool) -> {ty}\n{{\n    {body}\n}}\n"
            ));
            let test = if ty.starts_with('(') {
                format!("let (a_{name}, b_{name}) = {name}(6, true);\n    if a_{name} == 6 && b_{name} == 2")
            } else {
                format!("if {name}(6, true) == {expected}")
            };
            checks.push_str(&format!("    {test} {{ right += 1; }}\n"));
        }
    }
    text.push_str(&format!(
        "@id(\"app.main\")\nfn main() -> i64\n{{\n    let mut right = 0;\n{checks}    right\n}}\n"
    ));
    text
}

#[test]
fn return_takes_every_prefixed_and_parenthesized_operand() {
    let source = source();
    let written = program(&source);
    let errors = verify::verify(&written);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&written);
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    let right = (VALUES.len() * PLACES.len()).to_string();
    for native in [false, true] {
        let output = crate::probes::run_cli(&source, "returned-operands", native);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            right,
            "native: {native}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn a_returned_operand_outside_a_statement_keeps_the_return_help() {
    for value in ["1", "-1", "(1)", "!flag"] {
        let source = format!(
            "module test.returns;\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let flag = true;\n    let y = {{ return {value}; }};\n    y\n}}\n"
        );
        let found = parse(&source, Path::new("returns.spx")).unwrap_err();
        assert_eq!(found.code, "SPX-P106", "{value}: {found}");
        assert!(
            found.message.starts_with("`return` is not admitted"),
            "{found}"
        );
    }
}

/// `return` stays an ordinary name in a file that declares it.
#[test]
fn a_binding_named_return_keeps_its_arithmetic() {
    let source = "module test.returns;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let return = 5;\n    for i in 0..2 {\n        return -1;\n        0\n    }\n    return\n}\n";
    let output = crate::probes::run_cli(source, "returned-operands", false);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "5",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
