//! Internal refusals that ordinary checked source reaches (#2917): each one
//! names the file and the expression, and its help names a form that compiles.

use std::path::Path;

use semaprax::diagnostic::Diagnostic;
use semaprax::{hir, parse, verify};

const PRELUDE: &str = r#"module refusal.app;

@id("refusal.item")
record Item {
    @id("refusal.item.name")
    name: string,
}

@id("refusal.size")
fn size(text: borrow str) -> i64
{
    str_len_bytes(text)
}

@id("app.main")
fn main() -> i64
{
"#;

fn source(body: &str) -> String {
    format!("{PRELUDE}    {body}\n}}\n")
}

/// Source verification accepts `body`; resolution refuses it at `at`.
fn refused(body: &str, at: &str) -> Diagnostic {
    let source = source(body);
    let program = parse(&source, Path::new("refusal.spx")).unwrap();
    let found = verify::verify(&program);
    assert!(
        found.iter().all(|item| !item.severity.is_error()),
        "{body}: {found:?}"
    );
    let refusal = hir::resolve(&program).unwrap_err().remove(0);
    assert_eq!(refusal.code, "SPX-H006", "{body}: {refusal}");
    assert_eq!(refusal.path.as_deref(), Some("refusal.spx"), "{refusal}");
    let span = refusal
        .span
        .unwrap_or_else(|| panic!("{body}: {refusal} has no position"));
    assert!(
        source[span.start..].starts_with(at),
        "{body}: {refusal} points at {:?}",
        &source[span.start..span.end]
    );
    refusal
}

fn compiles(body: &str) {
    let program = parse(&source(body), Path::new("accepted.spx")).unwrap();
    if let Err(found) = hir::resolve(&program) {
        panic!("{body}: {found:?}");
    }
}

/// `help` quotes the fragment that `accepted` then uses.
fn advises(refusal: &Diagnostic, fragment: &str, accepted: &str) {
    let help = refusal.help.as_deref().unwrap_or_default();
    assert!(help.contains(fragment), "{refusal}");
    assert!(accepted.contains(fragment), "{accepted}");
    compiles(accepted);
}

/// A refusal of the whole function has no single expression to name.
#[test]
fn too_many_borrows_name_the_function_and_a_split_compiles() {
    let reads = |count: usize| "t += size(string_as_str(text)); ".repeat(count);
    let refusal = refused(
        &format!("let text = \"a\"; let mut t = 0; {}t", reads(300)),
        "{\n    let text",
    );
    let help = refusal.help.as_deref().unwrap_or_default();
    assert!(
        help.contains("move part of the body into a helper"),
        "{refusal}"
    );
    compiles(&format!(
        "let text = \"a\"; let mut t = part(string_as_str(text)); {}t\n}}\n\n\
         @id(\"refusal.part\")\nfn part(text: borrow str) -> i64\n{{\n    \
         let mut t = 0; {}t",
        reads(100),
        "t += size(text); ".repeat(200),
    ));
}

#[test]
fn text_reads_in_loops_name_the_call_and_a_bound_view() {
    advises(
        &refused(
            "let mut t = 0; for i in 0..3 { t += str_len_bytes(str\"abc\"); } t",
            "str_len_bytes(str\"abc\")",
        ),
        "let text = str\"abc\"; str_len_bytes(text)",
        "let mut t = 0; for i in 0..3 { t += { let text = str\"abc\"; str_len_bytes(text) }; } t",
    );
    advises(
        &refused(
            "let item = Item { name: \"a\" }; let mut t = 0; for i in 0..3 { let text = string_from_str(string_as_str(item.name)); t += string_len(text); } t",
            "string_from_str(",
        ),
        "let view = string_as_str(item.name); let text = string_from_str(view);",
        "let item = Item { name: \"a\" }; let mut t = 0; for i in 0..3 { let view = string_as_str(item.name); let text = string_from_str(view); t += string_len(text); } t",
    );
}

#[test]
fn a_view_name_blocks_replacing_its_owner_until_its_block_ends() {
    let advice = "let size = { let view = string_as_str(text); str_len_bytes(view) };";
    for change in ["text = text + \"b\";", "text = \"b\";"] {
        let at = change.trim_start_matches("text = ");
        let at = if at.starts_with("text") {
            "text + "
        } else {
            at
        };
        advises(
            &refused(
                &format!("let mut text = \"a\"; let view = string_as_str(text); let size = str_len_bytes(view); {change} size"),
                at,
            ),
            advice,
            &format!("let mut text = \"a\"; {advice} {change} size"),
        );
        advises(
            &refused(
                &format!("let mut text = \"a\"; let mut t = 0; while t < 3 {{ let view = string_as_str(text); t += str_len_bytes(view); {change} }} t"),
                at,
            ),
            advice,
            &format!("let mut text = \"a\"; let mut t = 0; while t < 3 {{ {advice} t += size; {change} }} t"),
        );
    }
}

#[test]
fn record_text_in_a_traversal_names_a_bound_field_view() {
    let items = "let items: Vec<Item> = [Item { name: \"a\" }]; let mut t = 0;";
    let advice = "let view = item.name; let text = string_from_str(view);";
    advises(
        &refused(
            &format!("{items} for borrow item in items {{ let text = string_from_str(item.name); t += string_len(text); }} t"),
            "string_from_str(",
        ),
        advice,
        &format!("{items} for borrow item in items {{ {advice} t += string_len(text); }} t"),
    );
}

#[test]
fn a_str_name_with_two_sources_names_its_value() {
    advises(
        &refused(
            "let name = \"abc\"; let ready = true; let view = if ready { string_as_str(name) } else { str\"none\" }; size(view)",
            "if ready",
        ),
        "if ready { size(string_as_str(name)) } else { size(str\"none\") }",
        "let name = \"abc\"; let ready = true; if ready { size(string_as_str(name)) } else { size(str\"none\") }",
    );
}

#[test]
fn a_loop_match_whose_arms_all_leave_names_the_match() {
    advises(
        &refused(
            "let mut total = 0; for i in 0..3 { let option = Option<i64>::Some { value: i }; match option { Some(v) => { continue; }, None => { break; }, } } total",
            "match option",
        ),
        "match option { Some(v) => { total += v; 0 }, None => { break; }, }",
        "let mut total = 0; for i in 0..3 { let option = Option<i64>::Some { value: i }; match option { Some(v) => { total += v; 0 }, None => { break; }, } } total",
    );
}
