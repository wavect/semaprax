//! `xs.map(|x| x * x).filter(|y| y > 4)`, one loop for the stages of a list (#3054).

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse};

const SOURCE: &str = r#"module test.list_chains;

@id("l.point")
record Point { @id("l.point.x") x: i64, @id("l.point.name") name: string, }

@id("l.squares")
fn squares(xs: Vec<i64>) -> Vec<i64> { xs.iter().map(|x| x * x).filter(|x| x % 2 == 0).collect() }

@id("l.shapes")
fn shapes(n: i64) -> i64
{
    let points = (0..n).map(|i| Point { x: i * 2, name: f"p{i}" });
    let total = points.fold(0, |total, p| total + p.x + string_len(p.name));
    let names = points.filter(|p| p.x > 2).map(|p| p.name).collect::<Vec<_>>();
    let long = names.any(|name| name == "p3");
    total + if long { 100 } else { 0 }
}

@id("l.mixed")
fn mixed(xs: Vec<i64>, limit: i64) -> i64
{
    if xs.any(|x| x > limit) { return 7; }
    let sum = xs.map(|x| x + limit).sum();
    let some = i64_from_usize(xs.filter(|x| x > 1).count());
    let small = sum < 1000 && xs.all(|x| x < 6);
    let weighed = xs.iter().enumerate().map(|(i, x)| i64_from_usize(i) * x).sum();
    let flags = xs.map(|x| x == 3);
    let rows = xs.map(|x| (0..x).map(|i| i + x).sum());
    let flag = flags[2];
    sum + some * 1000 + weighed * 3 + (if small { 10000 } else { 0 }) + (if flag { 100000 } else { 0 }) + rows.sum()
}

@id("l.failure")
fn failure() -> i64 { [1, 0].fold(8, |a, x| a / x) }

@id("app.main")
fn main() -> i64
{
    let xs = [1, 2, 3, 4];
    let texts = xs.map(|x| f"<{x}>");
    let even = squares(xs);
    let scale = [1.5, 2.0].fold(0.5, |scale, x| scale * x);
    let mut out = mixed(xs, 5) + mixed(xs, 2) + shapes(5) + even[1] + i64_from_usize(texts.len());
    if scale == 1.5 { out += 1000000; }
    out
}
"#;

#[test]
fn stages_run_on_every_engine() {
    // 113130 + 7 + 130 + 16 + 4 and the scale.
    agrees(SOURCE, "l", 1_113_287);
    web_repeats(SOURCE, 1_113_287);
}

#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("list-chains.spx");
    let program = parse(SOURCE, path).unwrap();
    let text = format::canonical(&program);
    assert!(!text.contains('|') || text.contains("||"), "{text}");
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}

/// The stages of one chain share a loop, and a taken name gets another one.
#[test]
fn a_chain_is_one_loop() {
    let source = "module test.one; @id(\"o.f\") fn f(xs: Vec<i64>) -> i64 { let ys = xs.map(|x| x + 1).filter(|x| x > 2).map(|y| y * 2); ys.sum() }\n@id(\"app.main\") fn main() -> i64 { f([1, 2]) }";
    let text = format::canonical(&semaprax::check(source, "one.spx").unwrap());
    // The sum is a provided function with its own loop.
    let (text, _provided) = text.split_once("fn main").unwrap();
    assert_eq!(text.matches("for ").count(), 1, "{text}");
    assert!(text.contains("let x_1 = x + 1;"), "{text}");
    assert!(
        text.contains("ys, x_1 * 2") || text.contains("ys.push(x_1 * 2)"),
        "{text}"
    );
}

#[test]
fn other_closures_name_the_loop() {
    for value in [
        "xs.map(|x| { return x; })",
        "xs.map(|x| parse(x)?)",
        "xs.filter(|mut x| x > 1)",
    ] {
        let source = format!(
            "module test.refused; @id(\"r.f\") fn f(xs: Vec<i64>) -> i64 {{ let ys = {value}; 0 }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}"
        );
        let error = parse(&source, Path::new("refused.spx")).unwrap_err();
        assert_eq!(error.code, "SPX-P201", "{value}: {error}");
        let help = error.help.unwrap_or_default();
        assert!(help.contains("for x in v"), "{value}: {help}");
    }
}
