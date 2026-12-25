//! Generic calls (#2880) and flat Copy record construction and `with`
//! updates (#2877) in loop bodies. Only Copy scalars take part, so an
//! iteration owns nothing extra; the interpreter, native C11 and Core Wasm
//! must return the same value.

use super::copy_try_engines::{engines_fail, engines_return};
use semaprax::{format, hir, parse, verify};
use std::path::Path;

const CORPUS: &str = r#"module test.loop_copy;

@id("copy.larger")
fn larger<T>(left: T, right: T, first: bool) -> T
{
    if first { left } else { right }
}

@id("copy.quotient")
fn quotient<T>(tag: T, value: i64) -> i64
    requires value < 5
{
    12 / value
}

@id("copy.pair")
record Pair<A, B> {
    @id("copy.pair.first")
    first: A,
    @id("copy.pair.second")
    second: B,
}

@id("copy.swap")
fn swap(pair: Pair<i64, bool>) -> Pair<bool, i64>
{
    Pair<bool, i64> { first: pair.second, second: pair.first }
}

@id("copy.point")
record Point {
    @id("copy.point.x")
    x: i64,
    @id("copy.point.y")
    y: i64,
}

@id("copy.moved")
fn moved(point: Point, by: i64) -> Point
{
    point with { x: point.x + by }
}

@id("copy.wide")
record Wide {
    @id("copy.wide.a")
    a: i64,
    @id("copy.wide.b")
    b: i32,
    @id("copy.wide.c")
    c: u8,
    @id("copy.wide.d")
    d: usize,
    @id("copy.wide.e")
    e: char,
    @id("copy.wide.f")
    f: f32,
    @id("copy.wide.g")
    g: f64,
    @id("copy.wide.h")
    h: bool,
    @id("copy.wide.i")
    i: i64,
    @id("copy.wide.j")
    j: i64,
}

@id("copy.bump")
fn bump(wide: Wide) -> Wide
{
    wide with { j: wide.j + 1 }
}
"#;

/// Declarations that own storage; only the refused programs use them.
const OWNED: &str = r#"
@id("copy.held")
record Held {
    @id("copy.held.text")
    text: string,
    @id("copy.held.count")
    count: i64,
}

@id("copy.carry")
fn carry<T>(value: own Pair<Bytes, T>) -> Pair<Bytes, T>
{
    value
}
"#;

const WIDE: &str =
    "Wide { a: i, b: 2i32, c: 3u8, d: 4usize, e: 'e', f: 1.5f32, g: 2.5, h: true, i: i * 2, j: 7 }";

fn program(body: &str) -> String {
    format!("{CORPUS}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {body}\n}}\n")
}

/// Every engine returns `expected`, and the canonical text means the same.
fn agree(body: &str, expected: i64) {
    let source = program(body);
    engines_return(&source, body, expected);
    let parsed = parse(&source, Path::new("loop-copy.spx")).unwrap();
    let canonical = format::canonical(&parsed);
    let again = parse(&canonical, Path::new("loop-copy.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical, "{body}");
    hir::validate(&hir::resolve(&again).unwrap()).unwrap();
}

#[test]
fn generic_calls_in_loop_bodies_agree() {
    agree(
        "let mut best = 0; for i in 0..10 { best = larger<i64>(i, best, i > best); } best",
        9,
    );
    // Nested calls, two instances of one template and a call in a condition.
    agree(
        "let mut sum = 0; let mut on = true; while larger<bool>(on, false, true) { sum = sum + larger<i64>(larger<i64>(1, 2, false), 50, sum < 6); on = larger<bool>(sum < 6, false, on); } sum",
        6,
    );
    // A generic record around a generic call.
    agree(
        "let mut pair = Pair<i64, bool> { first: 0, second: true }; for i in 0..4 { let back = swap(pair); pair = Pair<i64, bool> { first: larger<i64>(back.second, 0, back.first) + i, second: back.first }; } if pair.second { pair.first } else { 0 - 1 }",
        6,
    );
    // Over a vector, with early exits.
    agree(
        "let mut values = vec_with_capacity<i64>(3usize); values = vec_push<i64>(values, 4); values = vec_push<i64>(values, 9); values = vec_push<i64>(values, 6); let mut best = 0; for value in values { if value == 6 { break; } best = larger<i64>(value, best, value > best); } best",
        9,
    );
}

#[test]
fn a_failing_generic_call_selects_one_status() {
    engines_fail(
        &program("let mut sum = 0; for i in 0..3 { sum = sum + quotient<i64>(i, 2 - i); } sum"),
        "division in the third iteration",
        "semaprax.arithmetic.v1",
        4,
        "invalid division",
    );
    engines_fail(
        &program("let mut sum = 0; for i in 3..9 { sum = sum + quotient<bool>(true, i); } sum"),
        "precondition in the third iteration",
        "semaprax.contract.v1",
        1,
        "requires value < 5",
    );
}

#[test]
fn record_updates_in_loop_bodies_agree() {
    agree(
        "let mut p = Point { x: 1, y: 2 }; for i in 0..10 { p = p with { x: p.x + i }; } p.x * 10 + p.y",
        462,
    );
    // Fields evaluate left to right over the old value.
    agree(
        "let mut p = Point { x: 1, y: 2 }; let mut i = 0; while i < 3 { p = p with { y: p.x, x: p.x + p.y }; i = i + 1; } p.x * 10 + p.y",
        74,
    );
    agree(
        "let mut pair = Pair<i64, bool> { first: 1, second: false }; for i in 0..3 { pair = pair with { first: pair.first * 2, second: i == 2 }; } if pair.second { pair.first } else { 0 }",
        8,
    );
    agree(
        &format!("let mut i = 1; let mut w = {WIDE}; while i < 5 {{ w = w with {{ a: w.a + i, h: i == 4 }}; i = i + 1; }} if w.h {{ w.a * 100 + w.i * 10 + w.j }} else {{ 0 }}"),
        1127,
    );
    // An update as a call argument, a branch value and a plain read.
    agree(
        "let mut sum = 0; let start = Point { x: 1, y: 5 }; for i in 0..3 { let next = if i == 1 { start with { y: 7 } } else { start }; let shifted = moved(next with { x: i }, 10); sum = sum + shifted.x + next.y; } sum",
        50,
    );
    engines_fail(
        &program("let mut p = Point { x: 1, y: 2 }; for i in 0..3 { p = p with { x: 6 / (2 - i) }; } p.x"),
        "failing field",
        "semaprax.arithmetic.v1",
        4,
        "invalid division",
    );
}

#[test]
fn flat_copy_records_are_built_in_loop_bodies() {
    // No `@id`, passed to and returned by a function without one.
    agree(
        "let mut p = Point { x: 0, y: 0 }; for i in 0..5 { p = moved(Point { x: p.x, y: p.y + i }, 1); } p.x * 100 + p.y",
        510,
    );
    // Generic.
    agree(
        "let mut sum = 0; for i in 0..4 { let pair = Pair<i64, bool> { first: i, second: i > 1 }; sum = sum + if pair.second { pair.first } else { 10 }; } sum",
        25,
    );
    // More than eight fields of every scalar type.
    agree(
        &format!("let mut sum = 0; for i in 0..3 {{ let w = bump({WIDE}); if w.h {{ sum = sum + w.a + w.i + w.j; }} }} sum"),
        33,
    );
}

fn refused(body: &str) {
    let source = format!("{}{OWNED}", program(body));
    let parsed = parse(&source, Path::new("loop-copy.spx")).unwrap();
    let report = verify::verify(&parsed);
    assert!(
        report.iter().any(|item| item.code == "SPX-T252"),
        "{body}: {report:?}"
    );
    assert!(hir::resolve(&parsed).is_err(), "{body}");
}

#[test]
fn owned_values_stay_refused_and_forwarded_instances_follow_their_types() {
    for body in [
        // Owned parameters or results of a generic call.
        "let mut n = 0; for i in 0..2 { let next = carry<i64>(Pair<Bytes, i64> { first: bytes_zeroed(1usize), second: i }); n = n + 1; } n",
        "let start = Pair<Bytes, i64> { first: bytes_zeroed(1usize), second: 0 }; for i in 0..2 { let next = carry<i64>(start); } 0",
        // An owned record is never updated in place in a loop.
        "let mut held = Held { text: \"a\", count: 0 }; for i in 0..2 { held = held with { count: i }; } held.count",
        // A nested refusal is found through each admitted form.
        "let mut n = 0; for i in 0..2 { n = larger<i64>(if i > 0 { let raw = [1u8]; 1 } else { 0 }, n, true); } n",
        "let mut p = Point { x: 0, y: 0 }; for i in 0..2 { p = p with { x: if i > 0 { let raw = [1u8]; 1 } else { 0 } }; } p.x",
        "let mut p = Point { x: 0, y: 0 }; for i in 0..2 { p = Point { x: if i > 0 { let raw = [1u8]; 1 } else { 0 }, y: 0 }; } p.x",
    ] {
        refused(body);
    }
    // A template passes its type parameter on: right for scalars, not for a text.
    let template = |body: &str| {
        let source = format!(
            "{}\n@id(\"copy.walk\")\nfn walk<T>(value: T) -> T\n{{\n    let mut kept = value;\n    for i in 0..2 {{ let next = larger<T>(value, value, true); kept = next; }}\n    kept\n}}\n",
            program(body)
        );
        parse(&source, Path::new("loop-copy.spx")).unwrap()
    };
    let scalar = template("walk<i64>(1)");
    assert!(verify::verify(&scalar).is_empty());
    hir::validate(&hir::resolve(&scalar).unwrap()).unwrap();
    let report = verify::verify(&template("let kept = walk<string>(\"a\"); 0"));
    assert!(
        report.iter().any(|item| item.code == "SPX-T252"),
        "{report:?}"
    );
}
