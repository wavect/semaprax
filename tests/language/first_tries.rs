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

const FORMS_VALUE: i64 = 1_462_119;

const FORMS: &str = r#"module test.known_forms;

@id("k.light")
enum Light { @id("k.light.red") Red, @id("k.light.green") Green { @id("k.light.left") left: i64 }, }

@id("k.point")
struct Point { @id("k.point.x") x: i64, @id("k.point.total") total: i64, }

@id("k.read")
fn read(text: string) -> Result<i64, string>
{
    let n = match text.parse::<i64>() { Ok(n) => n, Err(_) => { return Err("no number"); }, };
    if let Ok(m) = "3".parse::<i64>() { Ok(n * m - n) } else { Ok(0) }
}

@id("k.digits")
fn digits(text: string) -> i64
{
    let mut result = 0;
    for c in text.chars() { result = result * 3 + c.to_digit(10).unwrap_or(5); }
    result
}

@id("k.search")
fn search(items: Vec<i64>, target: i64) -> Option<usize>
{
    let mut lo = 0;
    let mut hi = items.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if items[mid] == target {
            return Some(mid);
        } else if items[mid] < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    None
}

@id("k.held")
fn held(n: i64) -> i64
{
    let mut counts: Map<string, i64> = map_new();
    counts.insert("b", n);
    counts.insert("a", 4);
    let names = counts.keys();
    let held = counts.values();
    let result = Point { x: string_len(names[0] + names[1]), total: held[0] * 10 + held[1] };
    let light = if n > 3 { Light::Green { left: n } } else { Light::Red };
    result.x * 1000 + result.total + match light { Light::Red => 0, Light::Green { left } => left * 100, }
}

@id("k.failure")
fn failure() -> i64 { 1 / (digits("0") + 0) }

@id("app.main")
fn main() -> i64
{
    let mut out = "40".parse::<i64>().unwrap_or(1) + "x".parse::<i64>().unwrap_or(2);
    out += match read("21") { Ok(n) => n * 100, Err(e) => string_len(e), };
    out += match read("2x") { Ok(n) => n, Err(e) => string_len(e) * 10000, };
    out = out * 100 + digits("12a");
    for target in [7, 4, 11, 1] {
        out = (out * 7 + match search([1, 3, 5, 7, 9, 11], target) { Some(i) => i as i64, None => 9, }) % 1000003;
    }
    out * 3 + held(2) + held(5)
}
"#;

#[test]
fn forms_of_other_languages_run_on_every_engine() {
    agrees(FORMS, "k", FORMS_VALUE);
    let path = Path::new("known-forms.spx");
    let program = parse(FORMS, path).unwrap();
    let text = format::canonical(&program);
    for word in ["enum ", "struct ", "let result", ".parse", "to_digit"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
}

#[test]
fn a_parsed_f64_names_the_function() {
    let source =
        "module t; @id(\"app.main\") fn main() -> i64 { let x = \"1.5\".parse::<f64>(); 0 }";
    let error = parse(source, Path::new("t.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-P204");
    assert!(error.help.unwrap_or_default().contains("string_to_f64"));
}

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
