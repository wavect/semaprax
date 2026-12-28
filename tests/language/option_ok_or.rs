//! `option.ok_or(error)`, the `Result` with the value or the error (#3054).

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse};

const SOURCE: &str = r#"module test.option_ok_or;

@id("k.bad")
record Bad { @id("k.bad.code") code: i64, }

@id("k.half")
fn half(n: i64) -> Option<i64> { if n % 2 == 0 { Some(n / 2) } else { None } }

@id("k.name")
fn name(n: i64) -> Option<string> { if n > 3 { Some(f"n{n}") } else { None } }

@id("k.loud")
fn loud(n: i64) -> string { string_from_i64(100 / (n - 7)) }

@id("k.parsed")
fn parsed(text: borrow str) -> Result<i64, string>
{
    let n = string_to_i64(text).ok_or("no number")?;
    Ok(n + 1)
}

@id("k.beside")
fn beside(n: i64) -> Result<i64, string>
{
    let held = "held";
    let mut total = 0;
    for i in 0..n {
        let h = half(i * 2).ok_or("odd")?;
        total += half(h * 2 + n % 2).ok_or(f"odd {n}")?;
    }
    Ok(total + string_len(held))
}

@id("k.number")
fn number(n: i64) -> Result<i64, i64>
{
    let o = half(n);
    let h = o.ok_or(-3)?;
    Ok(h * 10)
}

@id("k.record")
fn record_error(n: i64) -> Result<i64, Bad>
{
    let h = half(n).ok_or(Bad { code: n })?;
    Ok(h)
}

@id("k.popped")
fn popped(n: i64) -> Result<i64, string>
{
    let mut items = [n, n + 1];
    let mut total = 0;
    for i in 0..n {
        let last = items.pop().ok_or("empty")?;
        total += last;
    }
    Ok(total)
}

@id("k.found")
fn found(n: i64) -> Result<i64, string>
{
    let mut ages: Map<string, i64> = map_new();
    ages.insert("n4", 40);
    let key = f"n{n}";
    let age = ages.get(key).ok_or("nobody")?;
    Ok(age)
}

@id("k.kept")
fn kept(n: i64) -> Result<string, string>
{
    let message = "none";
    let r = name(n).ok_or(message);
    let _kept = 1 / (string_len(message) - 3);
    r
}

@id("k.operand")
fn operand(n: i64) -> Result<i64, string> { Ok(half(n).ok_or("odd")? * 7) }

@id("k.text")
fn text(n: i64) -> Result<string, string>
{
    let found = name(n).ok_or("short")?;
    Ok(found + "!")
}

@id("k.eager")
fn eager(n: i64) -> Result<i64, string> { half(n).ok_or(loud(n)) }

@id("k.last")
fn last(n: i64) -> Result<bool, string>
{
    let items: Vec<bool> = [true];
    let o: Option<bool> = if n > 2 { Some(items[0]) } else { None };
    o.ok_or("few")
}

@id("k.size")
fn size(value: own Result<i64, string>) -> i64 { match value { Ok(n) => n, Err(e) => 0 - string_len(e), } }

@id("k.text-size")
fn text_size(value: own Result<string, string>) -> i64 { match value { Ok(t) => string_len(t) * 5, Err(e) => string_len(e), } }

@id("k.failure")
fn failure() -> i64
{
    let first = text_size(text(5));
    first + size(eager(7))
}

@id("app.main")
fn main() -> i64
{
    let mut sum = size(parsed("41")) + size(parsed("x")) * 100;
    for n in 0..7 {
        sum = sum * 3 + size(beside(n)) + size(popped(n)) * 2 + size(found(n)) * 3 + size(operand(n));
        sum = sum % 1000003 + text_size(kept(n)) + text_size(text(n)) * 2 + size(eager(n));
        sum += match number(n) { Ok(v) => v, Err(e) => e, };
        sum += match record_error(n) { Ok(v) => v, Err(e) => e.code * 2, };
        sum += match last(n) { Ok(_v) => 1, Err(e) => string_len(e), };
    }
    sum
}
"#;

#[test]
fn an_option_with_an_error_runs_on_every_engine() {
    agrees(SOURCE, "k", -872_430);
    web_repeats(SOURCE, -872_430);
}

#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("option-ok-or.spx");
    let program = parse(SOURCE, path).unwrap();
    let text = format::canonical(&program);
    assert!(!text.contains(".ok_or("), "{text}");
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}

/// What stays refused, and what its help says to write.
#[test]
fn other_uses_name_the_arms() {
    for (body, code, help) in [
        (
            "let n = half(n).ok_or(parsed(n))?; Ok(n)",
            "SPX-T203",
            "None => { return Err(",
        ),
        (
            "let n = half(n).ok_or_else(3)?; Ok(n)",
            "SPX-T203",
            "Some(v) => v",
        ),
        ("Ok(parsed(n).unwrap_or(4))", "SPX-T203", "Err(e) => 0"),
        (
            "let t = f\"{n}\"; Ok(half(n).ok_or(\"odd\")? + string_len(t))",
            "SPX-T218",
            "match",
        ),
    ] {
        let source = format!(
            r#"module test.ok_or_refused;
@id("r.bad") variant Bad {{ Odd, Low, }}
@id("r.half") fn half(n: i64) -> Option<i64> {{ if n > 3 {{ Some(n) }} else {{ None }} }}
@id("r.parsed") fn parsed(n: i64) -> Result<i64, string> {{ if n > 3 {{ Ok(n) }} else {{ Err("low") }} }}
@id("r.f") fn f(n: i64) -> Result<i64, string> {{ {body} }}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
        );
        let errors = semaprax::check(&source, "refused.spx").unwrap_err();
        let found = errors.iter().any(|error| {
            error.code == code
                && error
                    .help
                    .as_deref()
                    .is_some_and(|text| text.contains(help))
        });
        assert!(found, "{body}: {errors:?}");
    }
}
