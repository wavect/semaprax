//! A pattern inside a pattern, `Err(Bank::NoFunds { need }) => …`, as the chain
//! of `if` over values that are read once (#3054, #3056).

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse};

const SOURCE: &str = r#"module test.nested_patterns;

@id("n.bank")
variant Bank { @id("n.bank.no-funds") NoFunds { @id("n.bank.need") need: i64 }, @id("n.bank.no-account") NoAccount, @id("n.bank.locked") Locked { @id("n.bank.days") days: i64, @id("n.bank.hard") hard: bool }, }

@id("n.shape")
variant Shape { @id("n.shape.circle") Circle { @id("n.shape.r") r: i64 }, @id("n.shape.square") Square { @id("n.shape.side") side: i64 }, }

@id("n.tree-type")
variant Tree { @id("n.tree-type.leaf") Leaf { @id("n.tree-type.v") v: i64 }, @id("n.tree-type.add") Add { @id("n.tree-type.left") left: Tree, @id("n.tree-type.right") right: Tree }, }

@id("n.point")
record Point { @id("n.point.x") x: i64, @id("n.point.y") y: i64, }

@id("n.withdraw")
fn withdraw(have: i64, want: i64) -> Result<i64, Bank>
{
    if have == 0 { return Err(Bank::NoAccount); }
    if have == 1 { return Err(Bank::Locked { days: want, hard: want > 2 }); }
    if want > have { Err(Bank::NoFunds { need: want - have }) } else { Ok(have - want) }
}

@id("n.forward")
fn forward(have: i64, want: i64) -> Result<i64, Bank>
{
    let left = withdraw(have, want)?;
    Ok(left * 2)
}

@id("n.say")
fn say(have: i64, want: i64) -> i64
{
    match forward(have, want) {
        Ok(0) => 1000,
        Ok(a) => a,
        Err(Bank::NoFunds { need: 1 | 2 }) => 40,
        Err(Bank::NoFunds { need }) => need * 10,
        Err(Bank::Locked { days, hard: true }) => 100 + days,
        Err(Bank::Locked { days: _, hard: _ }) => 200,
        Err(Bank::NoAccount) => 300,
    }
}

@id("n.shape-of")
fn shape_of(n: i64) -> Option<Shape>
{
    if n > 3 { None } else { if n > 1 { Some(Shape::Circle { r: n }) } else { Some(Shape::Square { side: n }) } }
}

@id("n.area")
fn area(n: i64) -> i64
{
    if let Some(Shape::Circle { r }) = shape_of(n) { r * 3 } else if let Some(Shape::Square { side: 0 }) = shape_of(n) { 7 } else { 9 }
}

@id("n.pair")
fn pair(n: i64) -> Option<(i64, i64)> { if n > 2 { None } else { Some((n, n + 1)) } }

@id("n.point-of")
fn point_of(n: i64) -> Option<Point> { if n > 2 { None } else { Some(Point { x: n, y: n * n }) } }

@id("n.pairs")
fn pairs(n: i64) -> i64
{
    let a = match pair(n) { Some((0, b)) => b * 50, Some((a, b)) if a > 1 => a * b, Some((_, b)) => b, None => 11, };
    let b = match point_of(n) { Some(Point { x: 1, y }) => y + 5, Some(p) => p.x + p.y, None => 13, };
    a * 100 + b
}

@id("n.fold")
fn fold(tree: Tree) -> i64
{
    match tree {
        Tree::Add { left: Tree::Leaf { v: 0 }, right } => fold(right),
        Tree::Add { left, right } => fold(left) + fold(right),
        Tree::Leaf { v } => v,
    }
}

@id("n.tree")
fn tree(a: i64) -> i64
{
    fold(Tree::Add { left: Tree::Leaf { v: 0 }, right: Tree::Add { left: Tree::Leaf { v: a }, right: Tree::Leaf { v: 3 } } })
}

@id("n.word")
fn word(n: i64) -> Result<i64, string> { if n > 2 { Ok(n) } else { if n > 1 { Err("two") } else { Err(f"n{n}") } } }

@id("n.words")
fn words(n: i64) -> i64
{
    match word(n) { Ok(3) => 33, Ok(k) => k, Err("two") => 22, Err(why) => string_len(why), }
}

@id("n.drain")
fn drain(n: i64) -> i64
{
    let mut left = n;
    let mut total = 0;
    while let Some(Shape::Square { side }) = shape_of(1 - left) {
        total += side + 10;
        left -= 1;
        if left < 0 - 3 { break; }
    }
    if let Err(Bank::NoFunds { need }) = withdraw(2, n) { total += need; }
    total
}

@id("n.kept")
fn kept(n: i64) -> i64
{
    let r = withdraw(n, 2);
    let first = match r { Err(Bank::NoAccount) => { return 0 - 1; }, Err(e) => { return cost(e) + 1; }, Ok(a) => a, };
    first + 1
}

@id("n.cost")
fn cost(e: Bank) -> i64 { match e { Bank::NoFunds { need } => need, Bank::Locked { days, hard: _ } => days, Bank::NoAccount => 5, } }

@id("n.failure")
fn failure() -> i64 { say(5, 5) / (area(0) - 7) }

@id("app.main")
fn main() -> i64
{
    let mut out = 0;
    for a in 0..6 {
        for b in 0..6 { out = (out * 7 + say(a, b)) % 1000003; }
        out = (out * 5 + area(a) + pairs(a) * 3 + words(a) + drain(a) * 2 + kept(a) + tree(a)) % 1000003;
    }
    out
}
"#;

#[test]
fn patterns_inside_patterns_run_on_every_engine() {
    agrees(SOURCE, "n", 366_707);
    web_repeats(SOURCE, 366_707);
}

#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("nested-patterns.spx");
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

#[test]
fn refused_patterns_say_what_to_write() {
    for (rows, message, help) in [
        (
            "Ok(a) => a, Err(Bank::Low { by }) => by,",
            "no row for `Err(Bank::Gone)`",
            "Err(Bank::Gone) =>",
        ),
        (
            "Ok(a) => a, Err(Bank::Low { by: 1 }) => 1, Err(Bank::Gone) => 2,",
            "no row for `Err(Bank::Low { by: _ })`",
            "or `_ =>",
        ),
        (
            "Ok(a) => a, Err(Bank::Low { by: _ }) => 1, Err(_) => 2, Err(Bank::Gone) => 3,",
            "never reached",
            "patterns in it",
        ),
        (
            "Ok(0) => 1, Err(Bank::Lost) => 2, _ => 3,",
            "no case `Lost`",
            "one pattern",
        ),
        (
            "Ok(0) => 1, Err(Bank::Low { at }) => at, _ => 3,",
            "no field `at`",
            "by",
        ),
        ("Some(0) => 1, _ => 3,", "not `Option`", "one pattern"),
    ] {
        let source = format!(
            "module test.rows; @id(\"r.bank\") variant Bank {{ Low {{ by: i64 }}, Gone, }} @id(\"r.f\") fn f(a: Result<i64, Bank>) -> i64 {{ match a {{ {rows} }} }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}"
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
