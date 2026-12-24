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

const MIXED: &str = r#"module test.mixed;

@id("mixed.arm")
fn arm(n: i64) -> i64 { match n { 1 => { return 10; }, _ => 2, } }

@id("mixed.guarded")
fn guarded(n: i64) -> i64
    ensures result > 0
{
    match n { k if k > 2 => k, 1 => { let twice = n * 2; return twice; }, _ => { 7 }, }
}

@id("mixed.branch")
fn branch(n: i64) -> i64 { if n == 1 { return -n; } else { 2 } }

@id("mixed.last")
fn last(n: i64) -> i64 { if n == 1 { 5 } else { let k = n * 2; return k; } }

@id("mixed.chain")
fn chain(n: i64) -> i64
{
    if n == 9 { return 9; }
    let next = n + 1;
    if n == 1 { return next; } else if n == 2 { next * 2 } else { return 0; }
}

@id("mixed.nested")
fn nested(n: i64) -> i64
{
    if n > 0 { match n { 1 => { return 1; }, _ => 3, } } else { if n == 0 { return 4; } 5 }
}

@id("mixed.optional")
fn optional(value: Option<i64>) -> i64 { if let Some(v) = value { return v; } else { 8 } }

@id("mixed.made")
fn made(n: i64) -> Option<i64> { if n == 1 { return Some(6); } else { None } }

@id("mixed.down")
fn down(n: i64, total: i64) -> i64 { if n == 0 { return total; } else { down(n - 1, total + 1) } }

@id("app.main")
fn main() -> i64
{
    BODY
}
"#;

/// The last `if` or `match` of a function returns from one arm and gives its
/// value in another.
#[test]
fn a_final_choice_may_return_from_one_arm_only() {
    for (calls, expected) in [
        ("arm(1) * 10 + arm(3)", 102),
        ("guarded(1) * 100 + guarded(2) * 10 + guarded(5)", 275),
        ("branch(1) * 10 + branch(2)", -8),
        ("last(1) * 10 + last(2)", 54),
        (
            "chain(9) * 1000 + chain(1) * 100 + chain(2) * 10 + chain(3)",
            9260,
        ),
        (
            "nested(1) * 1000 + nested(2) * 100 + nested(0) * 10 + nested(-1)",
            1345,
        ),
        ("optional(made(1)) * 10 + optional(made(2))", 68),
        ("down(200, 0)", 200),
    ] {
        let source = MIXED.replace("BODY", calls);
        let written = program(&source);
        let errors = verify::verify(&written);
        assert!(errors.is_empty(), "{errors:?}");
        let canonical = format::canonical(&written);
        assert!(canonical.contains("return 10;"), "{canonical}");
        let explicit = program(&canonical);
        assert_eq!(format::canonical(&explicit), canonical);
        assert_eq!(
            graph::to_json(&written).unwrap(),
            graph::to_json(&explicit).unwrap()
        );
        crate::copy_try_engines::engines_return(&source, calls, expected);
    }
}

/// The arm that is not taken still releases its text.
#[test]
fn a_final_choice_returns_owned_text_from_either_arm() {
    let source = r#"module test.mixed;
@id("mixed.text")
fn text(n: i64, own_text: string) -> string { if n == 1 { return "abc"; } else { own_text } }
@id("mixed.joined")
fn joined(n: i64, tail: string) -> string
{
    let head = string_concat("<", ">");
    match n { 1 => { let all = string_concat(head, tail); return all; }, _ => tail, }
}
@id("app.main")
fn main() -> i64
{
    let first = string_len(text(1, "a")) * 1000 + string_len(text(2, "b")) * 100;
    first + string_len(joined(1, "cd")) * 10 + string_len(joined(2, "ef"))
}
"#;
    let written = program(source);
    let explicit = program(&format::canonical(&written));
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    for native in [false, true] {
        let output = crate::probes::run_cli(source, "returned-operands", native);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "3142",
            "native: {native}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// A choice that is not the final value keeps its refusal and its rewrite.
#[test]
fn a_mixed_choice_before_other_code_names_the_rewrite() {
    for body in [
        "if n == 1 { return 1; } else { 2 } 3",
        "match n { 1 => { return 1; }, _ => 2, } + 3",
        "if n == 1 { return 1; } else if n == 2 { 2 } else { return 3; } 4",
    ] {
        let source = format!("module test.mixed;\n@id(\"f\")\nfn f(n: i64) -> i64 {{ {body} }}\n");
        let found = parse(&source, Path::new("mixed.spx")).unwrap_err();
        assert_eq!(found.code, "SPX-P210", "{body}: {found}");
        let help = found.help.unwrap_or_default();
        assert!(help.contains("if a && b { return value; }"), "{help}");
    }
    let source = "module test.mixed;\n@id(\"f\")\nfn f(n: i64) -> i64 { let y = { return 1; }; if n == 1 { y } else { 2 } }\n";
    let found = parse(source, Path::new("mixed.spx")).unwrap_err();
    assert_eq!(found.code, "SPX-P106", "{found}");
}

const GOING_ON: &str = r#"module test.going_on;

@id("g.chain")
fn chain(n: i64) -> i64
{
    let mut t = n;
    if n > 5 { return 1; } else if n > 3 { t += 1; } else { return 3; }
    t * 10
}

@id("g.last")
fn last(n: i64) -> i64
{
    let mut t = 0;
    if n > 5 { t += 2; } else { return -n; }
    return t;
}

@id("g.nested")
fn nested(n: i64) -> i64
{
    let mut t = 0;
    if n > 5 { if n > 7 { return 8; } t += 2; } else if n > 3 { t += 1; }
    if t == 1 { return 7; }
    t
}

@id("g.text")
fn text(n: i64) -> string
{
    let mut s = "ab";
    if n > 5 { return s; } else if n > 3 { s += "cde"; } else { return "x"; }
    s
}

@id("g.optional")
fn optional(value: Option<i64>, n: i64) -> i64
{
    let mut t = n;
    if n > 5 { return 5; } else if let Some(v) = value { t += v; } else { return 6; }
    t
}

@id("g.checked")
fn checked(n: i64) -> i64
    ensures result != 9
{
    let mut t = n;
    if n == 9 { return n; } else if n > 3 { t += 1; } else { return 3; }
    t
}

@id("g.chains")
fn chains() -> i64
{
    chain(9) * 10000 + chain(4) * 100 + chain(1)
}

@id("g.lasts")
fn lasts() -> i64
{
    last(9) * 100 + last(4)
}

@id("g.nests")
fn nests() -> i64
{
    nested(9) * 1000 + nested(6) * 100 + nested(4) * 10 + nested(1)
}

@id("g.texts")
fn texts() -> i64
{
    string_len(text(9)) * 100 + string_len(text(4)) * 10 + string_len(text(1))
}

@id("g.optionals")
fn optionals() -> i64
{
    optional(Option<i64>::None {}, 9) * 100 + optional(Option<i64>::Some { value: 3 }, 1) * 10 + optional(Option<i64>::None {}, 1)
}

@id("g.passed")
fn passed() -> i64
{
    checked(4) * 10 + checked(1)
}

@id("g.failed")
fn failed() -> i64
{
    checked(9)
}
"#;

/// An `if` before further code may return from some arms while others go on.
#[test]
fn a_statement_choice_may_return_from_some_arms_on_every_engine() {
    let written = program(&format!(
        "{GOING_ON}\n@id(\"g.main\")\nfn main() -> i64\n{{\n    chains()\n}}\n"
    ));
    let canonical = format::canonical(&written);
    let explicit = program(&canonical);
    assert_eq!(canonical, format::canonical(&explicit));
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    super::text_contracts::assert_outcomes(
        GOING_ON,
        &[
            ("g.chains", "chains", "15003"),
            ("g.lasts", "lasts", "196"),
            ("g.nests", "nests", "8270"),
            ("g.texts", "texts", "251"),
            ("g.optionals", "optionals", "546"),
            ("g.passed", "passed", "53"),
            ("g.failed", "failed", "semaprax.contract.v1 2"),
        ],
    );
}
