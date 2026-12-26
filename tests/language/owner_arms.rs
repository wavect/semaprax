//! What a case holds as an owner, beside patterns inside patterns and guards,
//! and arms that yield a text or print (#3054).

use std::path::Path;

use super::owned_match_handoffs::web_repeats;
use super::owned_record_outcomes::agrees;
use semaprax::{format, graph, hir, parse};

/// Computed by a Python model of the same functions.
const EXPECTED: i64 = 752_957;

const SOURCE: &str = r#"module test.owner_arms;

@id("o.account")
record Account { @id("o.a.id") id: i64, @id("o.a.owner") owner: string, @id("o.a.balance") balance: i64, }

@id("o.bank")
variant Bank { @id("o.b.funds") NoFunds { @id("o.b.need") need: i64 }, @id("o.b.account") NoAccount, }

@id("o.msg")
variant Msg { @id("o.m.text") Text { @id("o.m.s") s: string }, @id("o.m.num") Num { @id("o.m.n") n: i64 }, @id("o.m.pair") Pair { @id("o.m.a") a: i64, @id("o.m.b") b: string }, @id("o.m.quit") Quit, }

@id("o.withdraw")
fn withdraw(a: Account, amount: i64) -> Result<Account, Bank>
{
    if amount == 0 { return Err(Bank::NoAccount); }
    if amount > a.balance { return Err(Bank::NoFunds { need: amount - a.balance }); }
    Ok(a with { balance: a.balance - amount, id: a.id + 1 })
}

@id("o.take")
fn take(amount: i64) -> i64
{
    let acc = Account { id: 1, owner: "ann", balance: 100 };
    match withdraw(acc, amount) {
        Ok(a) => a.balance * 10 + a.id + string_len(a.owner),
        Err(Bank::NoFunds { need }) => 0 - need,
        Err(Bank::NoAccount) => 7,
    }
}

@id("o.say")
fn say(amount: i64) -> string
{
    match withdraw(Account { id: 1, owner: "ann", balance: 100 }, amount) {
        Ok(a) => a.owner,
        Err(Bank::NoFunds { need: 1 }) => "one",
        Err(Bank::NoFunds { need }) if need > 50 => "far",
        Err(_) => "no",
    }
}

@id("o.make")
fn make(n: i64) -> Msg
{
    if n == 0 { return Msg::Quit; }
    if n == 1 { return Msg::Text { s: "one" }; }
    if n == 2 { return Msg::Text { s: "hello" }; }
    if n == 3 { return Msg::Pair { a: 4, b: "pair" }; }
    Msg::Num { n: n }
}

@id("o.word")
fn word(m: Msg) -> string
{
    match m { Msg::Text { s } => s, Msg::Num { n: 5 } => "five", Msg::Num { n } => string_from_i64(n), Msg::Pair { a, b } => b, _ => "quit", }
}

@id("o.size")
fn size(m: Msg) -> i64
{
    match m { Msg::Text { s } if s == "one" => 100, Msg::Text { s } => string_len(s), Msg::Num { n } if n > 5 => n * 2, Msg::Num { n } => n, _ => 9, }
}

@id("o.kind")
fn kind(m: Msg) -> string { match m { Msg::Text { s } => "text", Msg::Quit => "quit", _ => "other", } }

@id("o.twice")
fn twice(n: i64) -> i64
{
    let m = make(n);
    string_len(kind(m)) * 100 + string_len(kind(m))
}

@id("o.pick")
fn pick(n: i64) -> i64
{
    let name = match make(n) { Msg::Text { s } => s, Msg::Quit => "", _ => "zz", };
    if name == "" { return 0 - 3; }
    string_len(name)
}

@id("o.pair")
fn pair(n: i64) -> Option<(string, i64)> { if n > 2 { None } else { Some((string_from_i64(n * 50), n)) } }

@id("o.pairs")
fn pairs(n: i64) -> i64
{
    match pair(n) { Some((_, 0)) => 1, Some((key, value)) => string_len(key) * 10 + value, None => 3, }
}

@id("o.first")
fn first(out: i64, i: i64) -> i64
{
    (out * 31 + take(i * 25) + string_len(say(i * 25)) * 3 + string_len(word(make(i))) + size(make(i)) * 5) % 1000003
}

@id("o.failure")
fn failure() -> i64 { take(30) / (size(make(0)) - 9) }

@id("app.main")
fn main() -> i64
{
    let mut out = 0;
    for i in 0..8 {
        out = first(out, i);
        out = (out * 7 + twice(i) + pick(i) + pairs(i)) % 1000003;
    }
    out
}
"#;

#[test]
fn a_case_gives_its_owner_to_its_arm_on_every_engine() {
    agrees(SOURCE, "o", EXPECTED);
    web_repeats(SOURCE, EXPECTED);
}

#[test]
fn the_canonical_text_is_the_same_program() {
    let path = Path::new("owner-arms.spx");
    // A borrowed variant beside a record in a `Result` has no graph (`SPX-G410`).
    let (head, rest) = SOURCE.split_once("@id(\"o.twice\")").unwrap();
    let (_, rest) = rest.split_once("@id(\"o.pick\")").unwrap();
    let mut source = format!("{head}@id(\"o.pick\"){rest}");
    for (borrows, without) in [
        ("twice(i) + ", ""),
        (" + size(make(i)) * 5", ""),
        ("(size(make(0)) - 9)", "0"),
    ] {
        assert!(source.contains(borrows), "{borrows}");
        source = source.replace(borrows, without);
    }
    let program = parse(&source, path).unwrap();
    let text = format::canonical(&program);
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}
