//! `match borrow result` on an `Option<string>` result, on every engine.
//! See `docs/OWNED-PRELUDE-STRINGS-V1.md#reading-the-result-in-a-postcondition`.

use super::owned_prelude_strings::{
    interpreted, settled_native, settled_toolkit, settled_web_main,
};
use crate::backend_tools::command_available;
use semaprax::{format, graph, hir, parse, verify};
use serde_json::Value;
use std::path::Path;

/// Each case holds one owned text of three bytes, so every run allocates and
/// every failure has a caller's owner to release as well.
const SOURCE: &str = r#"module test.owned_postcondition_results;

@id("post.label")
fn label(kind: i64) -> Option<string>
    ensures match borrow result { Some(t) => if kind == 1 { t == "" } else { t == "é🙂" }, None => kind == 0, }
{
    if kind == 0 { None } else { if kind == 1 { Some("") } else { Some(string_concat("é", "🙂")) } }
}

@id("post.broken")
fn broken(kind: i64) -> Option<string>
    ensures match borrow result { Some(t) => kind != 0 && t == "é", None => kind == 0, }
{
    if kind == 1 { None } else { if kind == 0 { Some("") } else { Some(string_concat("z", "z")) } }
}

@id("post.early")
fn early(kind: i64) -> Option<string>
    ensures match borrow result { Some(t) => string_len(t) == kind, None => kind == 0, }
{
    let text = string_concat("é", "!");
    if kind == 0 { return None; }
    Some(text)
}

@id("post.sticky")
fn sticky(zero: i64) -> Option<string>
    ensures match borrow result { Some(t) => t == "other", None => true, }
    ensures 1 / zero == 1
{
    Some(string_concat("te", "xt"))
}

@id("post.arm")
fn failing_arm() -> Option<string>
    ensures match borrow result { Some(t) => 1 / (string_len(t) - 4) == 1, None => false, }
{
    Some(string_concat("te", "xt"))
}

@id("post.twice")
fn twice() -> Option<string>
    ensures match borrow result { Some(t) => t == "text", None => false, }
    ensures match borrow result { Some(t) => string_len(t) == 4, None => false, }
{
    Some(string_concat("te", "xt"))
}

@id("post.seen")
fn seen(value: borrow Option<string>) -> bool
{
    match borrow value { Some(t) => t == "text", None => false, }
}

@id("post.lent")
fn lent() -> Option<string>
    ensures seen(result)
{
    Some(string_concat("te", "xt"))
}

@id("post.size")
fn size(value: own Option<string>) -> i64
{
    match own value { Some(t) => string_len(t), None => 90, }
}

@id("case.none")
fn got_none() -> i64 { let held = string_concat("ab", "c"); size(label(0)) + string_len(held) }

@id("case.empty")
fn got_empty() -> i64 { let held = string_concat("ab", "c"); size(label(1)) + string_len(held) }

@id("case.text")
fn got_text() -> i64 { let held = string_concat("ab", "c"); size(label(2)) + string_len(held) }

@id("case.early-none")
fn early_none() -> i64 { let held = string_concat("ab", "c"); size(early(0)) + string_len(held) }

@id("case.early-text")
fn early_text() -> i64 { let held = string_concat("ab", "c"); size(early(3)) + string_len(held) }

@id("case.twice")
fn read_twice() -> i64 { let held = string_concat("ab", "c"); size(twice()) + string_len(held) }

@id("case.lent")
fn read_lent() -> i64 { let held = string_concat("ab", "c"); size(lent()) + string_len(held) }

@id("case.tag-some")
fn tag_some() -> i64 { let held = string_concat("ab", "c"); size(broken(0)) + string_len(held) }

@id("case.tag-none")
fn tag_none() -> i64 { let held = string_concat("ab", "c"); size(broken(1)) + string_len(held) }

@id("case.payload")
fn payload() -> i64 { let held = string_concat("ab", "c"); size(broken(2)) + string_len(held) }

@id("case.early-wrong")
fn early_wrong() -> i64 { let held = string_concat("ab", "c"); size(early(4)) + string_len(held) }

@id("case.sticky")
fn first_failure() -> i64 { let held = string_concat("ab", "c"); size(sticky(0)) + string_len(held) }

@id("case.arm")
fn arm_failure() -> i64 { let held = string_concat("ab", "c"); size(failing_arm()) + string_len(held) }

@id("app.main")
fn main() -> i64 { got_text() }
"#;

const FALSE_ENSURES: &str = "semaprax.contract.v1|2";

/// Case identity, the function behind it, and the one observation.
const CASES: &[(&str, &str, &str)] = &[
    ("case.none", "got_none", "ok|93"),
    ("case.empty", "got_empty", "ok|3"),
    ("case.text", "got_text", "ok|9"),
    ("case.early-none", "early_none", "ok|93"),
    ("case.early-text", "early_text", "ok|6"),
    ("case.twice", "read_twice", "ok|7"),
    ("case.lent", "read_lent", "ok|7"),
    // `Some("")` where `None` is due, and the reverse.
    ("case.tag-some", "tag_some", FALSE_ENSURES),
    ("case.tag-none", "tag_none", FALSE_ENSURES),
    // "zz" has the two bytes of "é".
    ("case.payload", "payload", FALSE_ENSURES),
    ("case.early-wrong", "early_wrong", FALSE_ENSURES),
    // The second clause would divide by zero; the first failure stays.
    ("case.sticky", "first_failure", FALSE_ENSURES),
    ("case.arm", "arm_failure", "semaprax.arithmetic.v1|4"),
];

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("owned-postcondition-results.spx")).unwrap()
}

fn observations() -> Vec<(&'static str, &'static str)> {
    CASES
        .iter()
        .map(|(id, _, expected)| (*id, *expected))
        .collect()
}

/// Every loan whose cause is an arm of a borrowing match.
fn match_loans<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| match_loans(item, found)),
        Value::Object(fields) => {
            if value["kind"] == "loan" && value["cause"]["kind"] == "match_borrow" {
                found.push(value);
            }
            fields.values().for_each(|item| match_loans(item, found));
        }
        _ => {}
    }
}

#[test]
fn a_borrowed_result_round_trips_in_source_and_graph() {
    let short = program(SOURCE);
    let errors = verify::verify(&short);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&short);
    assert!(
        canonical.contains("ensures match borrow result { "),
        "{canonical}"
    );
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    let json = graph::to_json(&short).unwrap();
    assert_eq!(json, graph::to_json(&explicit).unwrap());

    let resolved = hir::resolve(&short).unwrap();
    hir::validate(&resolved).unwrap();
    let document: Value = serde_json::from_str(&json).unwrap();
    let mut loans = Vec::new();
    match_loans(&document, &mut loans);
    for (id, clauses) in [("post.label", 1), ("post.broken", 1), ("post.twice", 2)] {
        let function = resolved
            .functions
            .iter()
            .find(|function| function.id.as_str() == id)
            .unwrap();
        let held = loans
            .iter()
            .filter(|loan| loan["origin"]["root"] == function.result_id.as_str())
            .collect::<Vec<_>>();
        // One loan for each of the two arms of a clause, each with an end.
        assert_eq!(held.len(), clauses * 2, "{id}");
        for loan in held {
            assert_eq!(loan["origin"]["projections"], serde_json::json!([]));
            assert!(!loan["ends"].as_array().unwrap().is_empty(), "{loan}");
        }
    }
}

#[test]
fn the_interpreter_reads_a_borrowed_result() {
    interpreted(SOURCE, &observations());
}

/// The probe aborts on a second or foreign free, requires zero live texts
/// after each call and an untouched destination after each failure.
#[test]
fn native_c_settles_a_borrowed_result_once() {
    settled_native(SOURCE, &observations());
}

#[test]
fn the_text_toolkit_settles_a_borrowed_result() {
    settled_toolkit(SOURCE, &observations());
}

#[test]
fn the_default_web_package_settles_a_borrowed_result() {
    if !command_available("node") {
        return;
    }
    let (head, _) = SOURCE.split_once("@id(\"app.main\")").unwrap();
    for (_, function, expected) in CASES {
        let source = format!("{head}@id(\"app.main\")\nfn main() -> i64 {{ {function}() }}\n");
        assert_eq!(settled_web_main(&program(&source)), *expected, "{function}");
    }
}

#[test]
fn a_borrowed_result_cannot_be_moved_changed_or_kept() {
    let optional = |clause: &str| {
        format!("@id(\"t.f\") fn f(n: i64) -> Option<string> {clause} {{ Some(\"x\") }}")
    };
    for (function, code) in [
        // Move the payload, or the whole result.
        (
            optional("ensures match borrow result { Some(t) => eat(t), None => true, }"),
            "SPX-O102",
        ),
        (
            optional("ensures match own result { Some(t) => true, None => true, }"),
            "SPX-O105",
        ),
        (optional("ensures eat_all(result)"), "SPX-O105"),
        // Change the payload.
        (
            optional("ensures match borrow result { Some(t) => { t = \"y\"; true }, None => true, }"),
            "SPX-U106",
        ),
        // Keep the payload after its arm.
        (
            optional("ensures string_len(match borrow result { Some(t) => t, None => \"\", }) == 1"),
            "SPX-T216",
        ),
        // No result exists before the body returns.
        (
            optional("requires match borrow result { Some(t) => true, None => true, }"),
            "SPX-T201",
        ),
        // Every case is written.
        (
            optional("ensures match borrow result { Some(t) => true, _ => true, }"),
            "SPX-O117",
        ),
        // Other owned results stay outside.
        (
            "@id(\"t.f\") fn f(n: i64) -> Result<i64, string> ensures match borrow result { Ok(v) => true, Err(e) => true, } { Ok(n) }".to_owned(),
            "SPX-O117",
        ),
        (
            "@id(\"t.v\") variant V { @id(\"t.v.a\") A { @id(\"t.v.a.s\") s: string, }, @id(\"t.v.b\") B {}, } @id(\"t.f\") fn f(n: i64) -> V ensures match borrow result { V::A { s } => true, V::B {} => true, } { V::A { s: \"x\" } }".to_owned(),
            "SPX-O117",
        ),
    ] {
        let source = format!(
            "module t; @id(\"t.eat\") fn eat(text: string) -> bool {{ string_len(text) > 0 }} @id(\"t.eat_all\") fn eat_all(value: own Option<string>) -> bool {{ match own value {{ Some(t) => true, None => false, }} }} {function} @id(\"app.main\") fn main() -> i64 {{ 0 }}"
        );
        let parsed = program(&source);
        let errors = verify::verify(&parsed);
        assert!(
            errors.iter().any(|error| error.code == code),
            "{code}: {source}\n{errors:?}"
        );
        assert!(hir::resolve(&parsed).is_err(), "{source}");
    }
}
