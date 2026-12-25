//! `match (a, b) { (Some(x), 1) => …, _ => … }`, a chain of `if` over values
//! that are read once (#3054).

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse};

const SOURCE: &str = r#"module test.tuple_match;

@id("m.step")
variant Step { @id("m.step.up") Up, @id("m.step.down") Down { @id("m.step.down.by") by: i64 }, @id("m.step.stay") Stay, }

@id("m.half")
fn half(n: i64) -> Option<i64> { if n % 2 == 0 { Some(n / 2) } else { None } }

@id("m.name")
fn name(n: i64) -> Option<string> { if n > 3 { Some(f"n{n}") } else { None } }

@id("m.parse")
fn parse(n: i64) -> Result<i64, string> { if n > 2 { Ok(n * 10) } else { Err("low") } }

@id("m.step-of")
fn step_of(n: i64) -> Step { if n == 0 { Step::Up } else { if n == 1 { Step::Down { by: 2 } } else { Step::Stay } } }

@id("m.sum")
fn sum(a: i64, b: i64) -> i64
{
    match (half(a), half(b)) {
        (Some(x), Some(y)) if x > y => x - y,
        (Some(x), Some(y)) => x + y,
        (Some(x), None) => x,
        (None, Some(y)) => y,
        (None, None) => 100,
    }
}

@id("m.kind")
fn kind(n: i64, on: bool, c: char) -> i64
{
    let r = match (n % 5, on, c) {
        (0, true, _) => 1,
        (1 | 2, _, 'a' | 'b') => 2,
        (3, false, 'z') | (4, false, 'z') => 3,
        (3..=4, false, other) if other != 'a' => 3,
        (m, true, 'a') => m * 10,
        _ => 5,
    };
    r + 1
}

@id("m.owned")
fn owned(a: i64, b: i64) -> string
{
    match (name(a), parse(b)) {
        (Some(text), Ok(n)) => f"{text}:{n}",
        (_, Err(why)) => why,
        (None, Ok(n)) if n > 40 => "big",
        (None, _) => "none",
    }
}

@id("m.steps")
fn steps(n: i64) -> i64
{
    let a = step_of(n % 3);
    match (a, step_of(n % 2)) {
        (Step::Up, Step::Up) => 1,
        (Step::Up, _) => 2,
        (Step::Down { by: _ }, Step::Up | Step::Down { by: _ }) => 3,
        (Step::Down { by: _ }, Step::Stay) => 4,
        (Step::Stay, _) => 5,
    }
}

@id("m.words")
fn words(word: borrow str, n: i64) -> i64
{
    match (word, n) { ("up" | "north", k) => k, ("down", k) => 0 - k, (_, 0) => 7, (other, _) => string_len(other), }
}

@id("m.loops")
fn loops(n: i64) -> i64
{
    let mut total = 0;
    for i in 0..n {
        match (half(i), i > 5) {
            (Some(x), false) => total += x,
            (Some(x), true) => { total += x * 100; },
            (None, true) => { break; }
            (None, false) => {}
        }
        match (i, total) { (3, _) => { continue; } (_, 1) => { total += 50; } _ => { total += 1; } }
        total += 1000;
    }
    total
}

@id("m.leave")
fn leave(a: i64, b: i64) -> i64
{
    let x = match (half(a), half(b)) { (Some(x), Some(y)) => x * y, _ => { return 0 - 1; }, };
    x + 1
}

@id("m.failure")
fn failure() -> i64 { let kept = owned(5, 5); string_len(kept) / (sum(2, 4) - 3) }

@id("app.main")
fn main() -> i64
{
    let mut out = 0;
    for a in 0..8 {
        for b in 0..5 {
            let text = owned(a, b);
            out = (out * 7 + sum(a, b) + string_len(text) * 3 + leave(a, b)) % 1000003;
            out += kind(a, b > 2, if b % 2 == 0 { 'a' } else { 'z' });
        }
        out = (out * 5 + steps(a) + loops(a + 2) + words("north", a) + words("down", a) * 2 + words("left", a % 2)) % 1000003;
    }
    out
}
"#;

#[test]
fn rows_over_several_values_run_on_every_engine() {
    agrees(SOURCE, "m", 194_238);
    web_repeats(SOURCE, 194_238);
}

#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("tuple-match.spx");
    let program = parse(SOURCE, path).unwrap();
    let text = format::canonical(&program);
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}

/// A body stands once, however many rows there are.
#[test]
fn a_body_is_not_repeated() {
    let rows: String = (0..40)
        .map(|n| {
            format!(
                "(Some({}), {n}) => 7000{n:02},",
                if n == 3 { "_x" } else { "_" }
            )
        })
        .collect();
    let source = format!(
        "module test.rows; @id(\"r.f\") fn f(a: Option<i64>, b: i64) -> i64 {{ match (a, b) {{ {rows} _ => 9, }} }}\n@id(\"app.main\") fn main() -> i64 {{ f(Some(1), 3) }}"
    );
    let text = format::canonical(&semaprax::check(&source, "rows.spx").unwrap());
    assert_eq!(text.matches("700033").count(), 1, "{text}");
}

#[test]
fn refused_rows_say_what_to_write() {
    for (rows, message, help) in [
        (
            "(Some(x), true) => x, (None, _) => 0,",
            "no row for `(Some(_), false)`",
            "(Some(_), false) =>",
        ),
        (
            "(_, true) => 1, (Some(x), _) => x,",
            "no row for `(None, false)`",
            "or `_ =>",
        ),
        (
            "(Some(x), y) => x, (None, _) => 0, _ => 3,",
            "never reached",
            "for the rest",
        ),
        (
            "(Some(x), true, 3) => x, _ => 3,",
            "another number of patterns",
            "one pattern for each value",
        ),
        (
            "(Some(x), x) => x, _ => 3,",
            "names `x` twice",
            "one pattern",
        ),
    ] {
        let source = format!(
            "module test.rows; @id(\"r.f\") fn f(a: Option<i64>, b: bool) -> i64 {{ match (a, b) {{ {rows} }} }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}"
        );
        let errors = semaprax::check(&source, "rows.spx").unwrap_err();
        let first = &errors[0];
        assert_eq!(first.code, "SPX-P206", "{rows}: {errors:?}");
        assert!(first.message.contains(message), "{rows}: {errors:?}");
        assert!(
            first.help.as_deref().unwrap_or_default().contains(help),
            "{rows}: {errors:?}"
        );
    }
}
