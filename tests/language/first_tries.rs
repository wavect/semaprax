//! What a first try writes: `?` with an error of the program, and `_` in the
//! scope of another `_` (#3054).

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse};

const EXPECTED: i64 = 418_817;

const SOURCE: &str = r#"module test.first_tries;

@id("f.bank")
variant Bank { @id("f.bank.no-funds") NoFunds { @id("f.bank.need") need: i64 }, @id("f.bank.closed") Closed, }

@id("f.point")
record Point { @id("f.point.x") x: i64, @id("f.point.y") y: i64, }

@id("f.withdraw")
fn withdraw(have: i64, want: i64) -> Result<i64, Bank>
{
    if have == 0 { return Err(Bank::Closed); }
    if want > have { Err(Bank::NoFunds { need: want - have }) } else { Ok(have - want) }
}

@id("f.twice")
fn twice(have: i64, want: i64) -> Result<i64, Bank>
{
    let left = withdraw(have, want)?;
    Ok(withdraw(left, want)? + withdraw(left, 1)?)
}

@id("f.loops")
fn loops(have: i64) -> Result<i64, Bank>
{
    let mut left = have;
    let mut total = 0;
    for i in 0..4 {
        left = withdraw(left, i)?;
        if i == 2 { withdraw(left, 1)?; }
        total += withdraw(left, 0)?;
    }
    return Ok(total + withdraw(have, 1)?);
}

@id("f.find")
fn find(n: i64) -> Option<Point> { if n % 3 == 2 { None } else { Some(Point { x: n, y: n + 1 }) } }

@id("f.joined")
fn joined(n: i64) -> Option<Point>
{
    let a = find(n)?;
    if a.x > 4 { let b = find(n + 2)?; return Some(b); }
    let b = find(n + 1)?;
    Some(Point { x: a.x + b.y, y: a.y })
}

@id("f.cost")
fn cost(r: Result<i64, Bank>) -> i64
{
    match r { Ok(n) => n, Err(Bank::NoFunds { need }) => need * 1000, Err(Bank::Closed) => 7, }
}

@id("f.ignored")
fn ignored(n: i64) -> i64
{
    let _ = find(n);
    let _ = f"{n}";
    let mut count = 0;
    for _ in 0..n {
        for _ in 0..2 { count += 1; }
        match find(n) { Some(_) => match withdraw(n, 1) { Ok(_) => { count += 10; }, Err(_) => { count += 100; }, }, None => { let _ = 5; } }
    }
    count
}

@id("f.failure")
fn failure() -> i64 { 10 / (cost(twice(0, 0)) - 7) }

@id("app.main")
fn main() -> i64
{
    let mut out = 0;
    for a in 0..9 {
        for b in 0..4 { out = (out * 7 + cost(twice(a, b))) % 1000003; }
        let at = match joined(a) { Some(p) => p.x * 10 + p.y, None => 3, };
        out = (out * 5 + cost(loops(a)) + at + ignored(a)) % 1000003;
    }
    out
}
"#;

#[test]
fn first_tries_run_on_every_engine() {
    agrees(SOURCE, "f", EXPECTED);
    web_repeats(SOURCE, EXPECTED);
}

#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("first-tries.spx");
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
