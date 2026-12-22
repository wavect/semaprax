//! `for item in values` over a `let mut` vector (#2879): admitted while the
//! loop body neither assigns nor moves the vector, with one result on the
//! interpreter, native C11 and Core Wasm.

use super::copy_try_engines::{engines_fail, engines_return};
use super::probes::{interpret_main, native_cli};
use crate::backend_tools::command_available;
use semaprax::{format, hir, parse, verify};
use std::path::Path;

/// `found` holds 1, 2 and 3; `seen` accumulates.
fn program(body: &str) -> String {
    format!(
        r#"module test.for_mutable;

@id("mut.total")
fn total(values: borrow Vec<i64>) -> i64
{{
    let mut sum = 0;
    for value in values {{
        sum = sum + value;
    }}
    sum
}}

@id("mut.drain")
fn drain(values: own Vec<i64>) -> usize
{{
    vec_len<i64>(values)
}}

@id("app.main")
fn main() -> i64
{{
    let mut found = vec_with_capacity<i64>(4usize);
    let mut seen = 0;
    found = vec_push<i64>(found, 1);
    found = vec_push<i64>(found, 2);
    found = vec_push<i64>(found, 3);
    {body}
}}
"#
    )
}

fn refusals(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&parse(source, Path::new("for-mutable.spx")).unwrap())
        .into_iter()
        .filter(|item| item.code == "SPX-T284")
        .collect()
}

#[test]
fn an_unchanged_mutable_vector_is_traversed_alike() {
    for (body, expected) in [
        ("for p in found { seen = seen * 10 + p; } seen", 123),
        // The vector stays usable, and may change between two loops.
        (
            "for p in found { seen = seen * 10 + p; } found = vec_push<i64>(found, 4); for p in found { seen = seen * 10 + p; } seen",
            1_231_234,
        ),
        // Reads and borrows inside the body.
        (
            "for p in found { seen = seen + p * total(found) + vec_get<i64>(found, 0usize); } seen",
            39,
        ),
        // `continue` and `break` leave the vector in place.
        (
            "for p in found { if p == 2 { continue; } seen = seen * 10 + p; } seen * 10 + total(found)",
            136,
        ),
        (
            "for p in found { if p == 2 { break; } seen = seen * 10 + p; } seen * 10 + total(found)",
            16,
        ),
        // Collecting into a second vector, as the refusal advises.
        (
            "let mut next = vec_with_capacity<i64>(4usize); for p in found { next = vec_push<i64>(next, p * 2); } for p in next { seen = seen * 10 + p; } seen",
            246,
        ),
    ] {
        engines_return(&program(body), body, expected);
    }
    let empty = program("found = vec_clear<i64>(found); for p in found { seen = seen + 1; } seen");
    engines_return(&empty, "empty", 0);
    engines_fail(
        &program("for p in found { seen = seen + 6 / (p - 2); } seen"),
        "failing body",
        "semaprax.arithmetic.v1",
        4,
        "invalid division",
    );
}

#[test]
fn the_admitted_form_is_canonical_and_validates() {
    let source = program("for p in found { seen = seen + p; } seen");
    let program = parse(&source, Path::new("for-mutable.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    assert!(canonical.contains("for p in found"));
    let again = parse(&canonical, Path::new("for-mutable.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}

#[test]
fn a_body_that_assigns_or_moves_the_vector_keeps_its_refusal_with_help() {
    for body in [
        "for p in found { found = vec_push<i64>(found, p); } seen",
        "for p in found { if p == 2 { found = vec_with_capacity<i64>(1usize); } } seen",
        "for p in found { seen = match p { 2 => { found = vec_with_capacity<i64>(1usize); 0 }, _ => 1, }; } seen",
        "for p in found { let mut i = 0; while i < 1 { found = vec_with_capacity<i64>(1usize); i = i + 1; } } seen",
        "for p in found { let stolen = found; } seen",
        "for p in found { if p == 2 { let stolen = found; } } seen",
        "for p in found { let size = drain(found); } seen",
    ] {
        let source = program(body);
        let found = refusals(&source);
        assert!(
            found.iter().any(|item| item
                .help
                .as_deref()
                .is_some_and(|help| help.contains("second vector"))),
            "{body}: {found:?}"
        );
        let parsed = parse(&source, Path::new("for-mutable.spx")).unwrap();
        assert!(hir::resolve(&parsed).is_err(), "{body}");
    }
    // `break` reaches the code after the loop, which may read the vector.
    let source = program("for p in found { if p == 2 { let stolen = found; break; } } seen");
    assert!(!refusals(&source).is_empty());
    // `return` does not, so the vector may move into it. See
    // `a_vector_may_move_into_a_return_from_the_loop`.
}

#[test]
fn a_vector_may_move_into_a_return_from_the_loop() {
    for (body, expected) in [
        ("for p in found { if p == 2 { let stolen = found; return 7; } } seen", 7),
        ("for p in found { if p == 9 { let stolen = found; return 7; } seen += p; } seen + vec_get<i64>(found, 0usize)", 7),
        ("for p in found { if p == 2 { let more = vec_push<i64>(found, p); return vec_get<i64>(more, 3usize); } } seen", 2),
    ] {
        engines_return(&program(body), body, expected);
    }
    // Nothing reads the vector after the move.
    let source = program("for p in found { if p == 2 { let stolen = found; return vec_get<i64>(found, 0usize); } } seen");
    let errors = verify::verify(&parse(&source, Path::new("for-mutable.spx")).unwrap());
    assert!(
        errors.iter().any(|item| item.code == "SPX-O101"),
        "{errors:?}"
    );
}

#[test]
fn a_computed_source_stays_refused_and_a_mutable_text_is_only_read() {
    let body = "for p in vec_clear<i64>(found) { seen = seen + p; } seen";
    assert!(!refusals(&program(body)).is_empty(), "{body}");
    let body = "let mut text = \"ab\"; for p in text { seen = seen + 1; } seen + string_len(text)";
    // `text_for` runs mutable texts on Core Wasm; the host used here has no text.
    let outcome = interpret_main(&program(body), body)["payload"]["outcome"].clone();
    assert_eq!(outcome["value"], "4", "{outcome}");
    if command_available("clang") {
        let (success, stdout, stderr) = native_cli(&program(body), body);
        assert!(success, "{stderr}");
        assert_eq!(stdout, "4");
    }
    let body = "let mut text = \"ab\"; for p in text { text = text + \"x\"; } seen";
    // The loan rule belongs to HIR, which `check` and `run` always analyze.
    let changed = parse(&program(body), Path::new("for-mutable.spx")).unwrap();
    let errors = hir::analyze(&changed).diagnostics;
    assert!(
        errors.iter().any(|item| item.code == "SPX-H006"),
        "{errors:?}"
    );
}
