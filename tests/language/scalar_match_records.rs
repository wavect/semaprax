//! Flat Copy records selected by a `match` on a Copy scalar (#2855): the
//! interpreter, native C11 and Core Wasm agree, and every other aggregate
//! result keeps `SPX-T258`.

use super::copy_try_engines::{engines_fail, engines_return};
use crate::probes::checked_scalar_wasm;
use semaprax::{format, graph, hir, parse, verify};
use std::path::Path;

const CORPUS: &str = r#"module test.scalar_records;

@id("rec.v")
record V {
    @id("rec.v.x")
    x: i64,
    @id("rec.v.ok")
    ok: bool,
}

@id("rec.span")
record Span {
    @id("rec.span.lo")
    lo: i64,
    @id("rec.span.hi")
    hi: i64,
}
    requires lo <= hi

@id("rec.pick")
fn pick(k: i64) -> V
{
    match k {
        0 => V { x: 1, ok: true },
        1 | 2 => V { x: k * 10, ok: false },
        n if n > 50 => V { x: n / (n - 60), ok: true },
        n => V { x: n, ok: false },
    }
}

@id("rec.code")
fn code(value: V) -> i64
{
    if value.ok { value.x } else { 0 - value.x }
}

@id("rec.kind")
fn kind(letter: char, flag: bool, small: u8, wide: i32, index: usize) -> V
{
    let a = match letter { 'a' => V { x: 1, ok: flag }, _ => V { x: 2, ok: flag }, };
    let b = match flag { true => a with { x: a.x + 10 }, _ => a, };
    let c = match small { 7u8 => V { x: b.x + 100, ok: b.ok }, _ => b, };
    let d = match wide { -3i32 => V { x: c.x + 1000, ok: c.ok }, _ => c, };
    match index { 9usize => V { x: d.x + 10000, ok: d.ok }, _ => d, }
}

@id("rec.nested")
fn nested(k: i64, j: i64) -> V
{
    let base = pick(k);
    match j {
        0 => base,
        1 => match k { 0 => V { x: 70, ok: true }, _ => pick(k + 1), },
        2 => if base.ok { V { x: 80, ok: true } } else { base },
        _ => { let y = base.x + j; V { x: y, ok: true } },
    }
}

@id("rec.wide")
record Wide {
    @id("rec.wide.a")
    a: u8,
    @id("rec.wide.b")
    b: f64,
    @id("rec.wide.c")
    c: char,
    @id("rec.wide.d")
    d: usize,
    @id("rec.wide.e")
    e: bool,
    @id("rec.wide.f")
    f: i32,
    @id("rec.wide.g")
    g: f32,
    @id("rec.wide.h")
    h: i64,
}

@id("rec.widen")
fn widen(k: i64) -> i64
{
    let w = match k {
        0 => Wide { a: 255u8, b: 1.5, c: 'z', d: 3usize, e: true, f: -29i32, g: 2.5f32, h: 4 },
        _ => Wide { a: 1u8, b: 0.5, c: 'y', d: 4usize, e: false, f: 7i32, g: 0.25f32, h: k },
    };
    let low = w.a == 255u8 && w.b == 1.5 && w.c == 'z' && w.d == 3usize && w.e && w.f == -29i32 && w.g == 2.5f32;
    let high = w.a == 1u8 && w.b == 0.5 && w.c == 'y' && w.d == 4usize && !w.e && w.f == 7i32 && w.g == 0.25f32;
    w.h * 10 + if low { 1 } else { if high { 2 } else { 3 } }
}

@id("rec.looped")
fn looped(limit: i64) -> i64
{
    let mut i = 0;
    let mut total = 0;
    while i < limit {
        let v = match i { 0 => V { x: 5, ok: true }, 3 => V { x: 7, ok: false }, n => V { x: n, ok: true }, };
        total = total * 2 + v.x + if v.ok { 1 } else { 0 };
        i = i + 1;
        0
    }
    total
}

@id("rec.checked")
fn checked(k: i64) -> i64
{
    let span = match k { 0 => Span { lo: 1, hi: 4 }, n => Span { lo: n, hi: 9 }, };
    span.hi - span.lo
}

@id("rec.twice")
fn twice(k: i64) -> i64
{
    let one = match k { 0 => V { x: 1, ok: true }, _ => V { x: 2, ok: true }, };
    let two = match k { 0 => V { x: 3, ok: true }, _ => V { x: 4, ok: true }, };
    one.x * 10 + two.x
}
"#;

fn program(expression: &str) -> String {
    format!("{CORPUS}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {expression}\n}}\n")
}

#[test]
fn selected_records_agree_on_every_engine() {
    for (expression, expected) in [
        // Literal, or-pattern, guard and binding arms.
        ("code(pick(0))", 1),
        ("code(pick(2))", -20),
        ("code(pick(70))", 7),
        ("code(pick(9))", -9),
        // Every refutable scalar type, chained through record results.
        ("code(kind('a', true, 7u8, -3i32, 9usize))", 11111),
        ("code(kind('b', false, 1u8, 3i32, 1usize))", -2),
        // Nested matches, calls, `if` and block arms.
        ("code(nested(0, 1))", 70),
        ("code(nested(1, 1))", -20),
        ("code(nested(0, 2))", 80),
        ("code(nested(1, 2))", -10),
        ("code(nested(4, 5))", 9),
        ("looped(5)", 143),
        // Two results in one frame, and all eight field types.
        ("twice(0) * 100 + twice(1)", 1324),
        ("widen(0)", 41),
        ("widen(6)", 62),
        ("checked(0)", 3),
        ("checked(5)", 4),
    ] {
        engines_return(&program(expression), expression, expected);
    }
}

#[test]
fn only_the_selected_arm_runs_and_its_failure_is_kept() {
    // `pick(9)` above skips the guarded division; `pick(60)` selects it.
    engines_fail(
        &program("code(pick(60))"),
        "code(pick(60))",
        "semaprax.arithmetic.v1",
        4,
        "invalid division",
    );
    let source = program("checked(10)");
    engines_fail(
        &source,
        "checked(10)",
        "semaprax.contract.v1",
        1,
        "requires lo <= hi",
    );
    if let Some(stdout) = checked_scalar_wasm(&source, "checked(10)", "scalar-records.spx") {
        assert_eq!(stdout, "contract-failure");
    }
}

#[test]
fn source_hir_and_graph_agree_on_the_joined_record() {
    let source = program("code(pick(0))");
    let program = parse(&source, Path::new("scalar-records.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let reparsed = parse(
        &format::canonical(&program),
        Path::new("scalar-records.spx"),
    )
    .unwrap();
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
    let graph: serde_json::Value =
        serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    let pick = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "rec.pick")
        .unwrap();
    let tail = &pick["body"]["tail"];
    assert_eq!(tail["kind"], "match");
    for arm in tail["arms"].as_array().unwrap() {
        assert_eq!(arm["value"]["record"], "rec.v");
    }
}

/// Error codes for a scalar match whose two arms are `first` and `second`.
fn codes(declarations: &str, result: &str, first: &str, second: &str) -> Vec<&'static str> {
    let source = format!(
        "module test.refused_records;\n{declarations}\n\
         @id(\"no.pick\") fn pick(k: i64) -> {result} {{ match k {{ 0 => {first}, _ => {second}, }} }}\n\
         @id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    );
    let program = parse(&source, Path::new("refused-records.spx")).unwrap();
    verify::verify(&program)
        .into_iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn other_aggregate_results_stay_refused() {
    let nested = "@id(\"no.i\") record I { @id(\"no.i.x\") x: i64, }
        @id(\"no.r\") record R { @id(\"no.r.i\") i: I, }";
    let owned = "@id(\"no.r\") record R { @id(\"no.r.b\") b: Bytes, }";
    let fields = (0..9)
        .map(|index| format!("@id(\"no.r.f{index}\") f{index}: i64,"))
        .collect::<String>();
    let nine = format!("@id(\"no.r\") record R {{ {fields} }}");
    let nine_value = format!(
        "R {{ {} }}",
        (0..9)
            .map(|index| format!("f{index}: k, "))
            .collect::<String>()
    );
    let generic = "@id(\"no.r\") record R<T> { @id(\"no.r.x\") x: T, }";
    for (declarations, result, value) in [
        (nested, "R", "R { i: I { x: 1 } }"),
        (owned, "R", "R { b: bytes_zeroed(1usize) }"),
        (nine.as_str(), "R", nine_value.as_str()),
        (generic, "R<i64>", "R<i64> { x: 1 }"),
    ] {
        let codes = codes(declarations, result, value, value);
        assert_eq!(
            codes.iter().filter(|code| **code == "SPX-T258").count(),
            2,
            "{value}: {codes:?}"
        );
    }
    // A by-value arm may now return a single owner, including Bytes.
    assert!(codes("", "Bytes", "bytes_zeroed(1usize)", "bytes_zeroed(2usize)").is_empty());
    // Two admitted records still have to be the same record.
    let two = "@id(\"no.a\") record A { @id(\"no.a.x\") x: i64, }
        @id(\"no.b\") record B { @id(\"no.b.x\") x: i64, }";
    assert!(codes(two, "A", "A { x: 1 }", "B { x: 1 }").contains(&"SPX-T259"));
}
