//! A parameter that the body changes (#3068): it owns its argument, and where
//! the caller uses the argument afterwards the refusal shows a form that runs.

use super::default_prints;
use semaprax::diagnostic::Diagnostic;
use semaprax::{parse, verify};
use std::path::Path;

/// The declared parameter has no mode in any of these.
#[test]
fn a_changed_parameter_owns_its_argument() {
    for (body, expected) in [
        ("fn f(m: Map<i64, i64>) -> i64 { m[3] = 1; m.len() as i64 } fn main() { println(f({})); }", "1\n"),
        ("fn f(v: Vec<i64>) -> i64 { v.push(3); v.sort(); v[0] } fn main() { println(f([4, 5])); }", "3\n"),
        ("fn f(v: Vec<i64>) -> i64 { let mut n = 0; while let Some(x) = v.pop() { n = n * 10 + x; } n } fn main() { println(f([4, 5])); }", "54\n"),
    ] {
        default_prints(body, 0, expected);
    }
    // One change of a field decides the mode as well.
    let shop = "record Shop { items: Vec<i64>, stock: Map<string, i64>, n: i64 }\nfn made() -> Shop { Shop { items: [5, 7], stock: {}, n: 1 } }\n";
    for (body, expected) in [
        ("s.items.push(1); s.items.len() as i64", "3\n"),
        ("s.items[0] = 4; s.items[0]", "4\n"),
        ("s.items[1] += 4; s.items[1]", "11\n"),
        ("s.stock[\"k\"] = 4; s.stock[\"k\"]", "4\n"),
        ("s.items.pop(); s.items.len() as i64", "1\n"),
        (
            "for i in 0..3 { s.items.push(i); } s.items.len() as i64 + s.n",
            "6\n",
        ),
    ] {
        let source = format!(
            "{shop}fn f(s: Shop) -> i64 {{ {body} }}\nfn main() {{ println(f(made())); }}\n"
        );
        default_prints(&source, 0, expected);
    }
}

fn refusals(source: &str) -> Vec<Diagnostic> {
    match parse(source, Path::new("back.spx")) {
        Err(error) => vec![error],
        Ok(program) => verify::verify(&program)
            .into_iter()
            .filter(|item| item.severity.is_error())
            .collect(),
    }
}

fn refused(source: &str, code: &str, forms: &[&str]) {
    let found = refusals(source);
    let helps = |row: &Diagnostic| {
        let help = row.help.as_deref().unwrap_or_default();
        forms.iter().all(|form| help.contains(form))
    };
    assert!(
        found.iter().any(|row| row.code == code && helps(row)),
        "{source}: {found:?}"
    );
}

#[test]
fn a_later_use_shows_the_form_that_gives_the_value_back() {
    refused(
        "fn put(v: Vec<i64>, k: i64) { v.push(k); }\nfn main() { let mut v: Vec<i64> = []; put(v, 3); println(v.len()); }",
        "SPX-O101",
        &["fn put(…, v: Vec<i64>, …) -> Vec<i64> { …; v }", "v = put(…, v, …);"],
    );
    default_prints(
        "fn put(v: Vec<i64>, k: i64) -> Vec<i64> { v.push(k); v }\nfn main() { let mut v: Vec<i64> = []; v = put(v, 3); v = put(v, 4); println(v.len()); }",
        0,
        "2\n",
    );
    refused(
        "fn put(m: Map<i64, i64>, k: i64) { m[k] = 1; }\nfn main() { let mut m: Map<i64, i64> = {}; put(m, 3); println(m.len()); }",
        "SPX-O101",
        &["-> Map<i64, i64> { …; m }", "let mut next = put(…, m, …);"],
    );
    default_prints(
        "fn put(m: Map<i64, i64>, k: i64) -> Map<i64, i64> { m[k] = 1; m }\nfn main() { let mut m: Map<i64, i64> = {}; let mut next = put(m, 3); next[4] = 1; println(next.len()); }",
        0,
        "2\n",
    );
    refused(
        "fn fib(n: i64, memo: Map<i64, i64>) -> i64 {
    if n < 2 { return n; }
    if memo.contains_key(n) { return memo[n]; }
    let r = fib(n - 1, memo) + fib(n - 2, memo);
    memo[n] = r;
    r
}
fn main() { println(fib(30, {})); }",
        "SPX-O101",
        &[
            "-> (i64, Map<i64, i64>) { …; (value, memo) }",
            "let (value, next) = fib(",
        ],
    );
    default_prints(
        "fn fib(n: i64, memo: Map<i64, i64>) -> (i64, Map<i64, i64>) {
    if n < 2 { return (n, memo); }
    if memo.contains_key(n) { let known = memo[n]; return (known, memo); }
    let (a, one) = fib(n - 1, memo);
    let (b, two) = fib(n - 2, one);
    let mut next = two;
    next[n] = a + b;
    (a + b, next)
}
fn main() { let (value, memo) = fib(50, {}); println(\"{value} {memo.len()}\"); }",
        0,
        "12586269025 49\n",
    );
}

#[test]
fn a_reference_shows_the_form_that_runs() {
    refused(
        "fn put(v: &mut Vec<i64>, k: i64) { v.push(k); }\nfn main() { }",
        "SPX-P002",
        &["fn f(v: Vec<i64>) -> Vec<i64> { …; v }", "`v = f(v);`"],
    );
    refused(
        "fn put(m: &mut Map<string, i64>) -> Map<string, i64> { m[\"a\"] = 1; m }\nfn main() { }",
        "SPX-P002",
        &["-> Map<string, i64> { …; m }", "`let mut next = f(m);`"],
    );
    refused(
        "fn put(v: Vec<i64>) -> Vec<i64> { v.push(1); v }\nfn main() { let mut v = [1]; put(&mut v); }",
        "SPX-P002",
        &["pass the name alone", "`x = f(x);`"],
    );
}

fn round_trip(source: &str) -> String {
    let path = Path::new("writeback.spx");
    let parsed = parse(source, path).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let text = semaprax::format::canonical(&parsed);
    let explicit = parse(&text, path).unwrap_or_else(|error| panic!("{error}\n{text}"));
    assert_eq!(semaprax::format::canonical(&explicit), text);
    assert_eq!(
        semaprax::graph::to_json(&parsed).unwrap(),
        semaprax::graph::to_json(&explicit).unwrap(),
        "{text}"
    );
    text
}

const WRITEBACK: &str = r#"module app.writeback;
@id("wb.put")
fn put(m: &mut Map<i64, i64>, key: i64, divisor: i64) {
    m[key] = 4;
    m[key] = 12 / divisor;
}
@id("wb.main")
fn main() -> i64 {
    let mut m: Map<i64, i64> = map_new(2usize);
    put(&mut m, 1, 2);
    put(&mut m, 2, 3);
    m[1] = m[1] + 1;
    m[1] * 10 + m[2]
}
"#;

#[test]
fn map_writeback_publishes_only_success_and_balances_each_owner() {
    use super::super::map_collections_v2::native_balances_owners;
    let text = round_trip(WRITEBACK);
    assert!(text.contains("own Map<i64, i64>"), "{text}");
    assert!(!text.contains("&mut"), "{text}");
    default_prints(WRITEBACK, 74, "");
    native_balances_owners(WRITEBACK, &[("wb.main", "ok|74")]);

    let failed = WRITEBACK.replace("2, 3);", "2, 0);");
    super::default_fails(&failed, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
    native_balances_owners(&failed, &[("wb.main", "semaprax.arithmetic.v1|4")]);

    let full = WRITEBACK.replace("2usize", "1usize");
    native_balances_owners(&full, &[("wb.main", "semaprax.map.v2|1")]);
}

const MEMO: &str = r#"fn fib(n: i64, memo: &mut Map<i64, i64>) -> i64 {
    if n < 2 { return n; }
    if memo.contains_key(n) { return memo[n]; }
    let a = fib(n - 1, &mut memo);
    let b = fib(n - 2, &mut memo);
    let r = a + b;
    memo[n] = r;
    r
}
fn main() {
    let mut memo: Map<i64, i64> = {};
    let value = fib(50, &mut memo);
    println("{} {} {}", value, memo.len(), memo[49]);
}
"#;

#[test]
fn map_writeback_threads_recursive_results_in_call_order() {
    round_trip(MEMO);
    default_prints(MEMO, 0, "12586269025 49 7778742049\n");
}

#[test]
fn mutable_parameters_take_ownership_by_value() {
    for declaration in ["mut m: Map<i64, i64>", "m: mut Map<i64, i64>"] {
        let source = format!(
            "fn update({declaration}) -> i64 {{ m[1] = 7; m[1] }}\nfn main() -> i64 {{ update({{}}) }}"
        );
        assert!(round_trip(&source).contains("own Map<i64, i64>"));
        default_prints(&source, 7, "");
    }
    default_prints(
        "fn push(mut v: Vec<i64>) -> i64 { v.push(2); v[1] } fn main() -> i64 { push([1]) }",
        2,
        "",
    );
    refused(
        "fn put(mut m: Map<i64, i64>) { m[1] = 3; } fn main() { let mut m: Map<i64, i64> = {}; put(m); println(m.len()); }",
        "SPX-O101",
        &["Map<i64, i64>"],
    );
}

#[test]
fn map_writeback_refuses_aliases_immutable_locals_and_joins() {
    for body in [
        "let mut m: Map<i64, i64> = {}; put(&mut m, m[1]);",
        "let m: Map<i64, i64> = {}; put(&mut m, 1);",
        "let mut m: Map<i64, i64> = {}; if true { put(&mut m, 1); }",
        "let mut m: Map<i64, i64> = {}; put(m, 1);",
        "let mut m: Map<i64, i64> = {}; while false { put(&mut m, 1); }",
        "let mut m: Map<i64, i64> = {}; put(&mut m, 1); let mut m: Map<i64, i64> = {};",
        "let mut m: Map<i64, i64> = {}; put(&mut m, 1); let (m, n) = (1, 2);",
        "let mut m: Map<i64, i64> = {}; put(&mut m, 1); let f = |m: i64| m;",
        "let alias = put; let mut m: Map<i64, i64> = {}; alias(&mut m, 1);",
        "let mut m: Map<i64, i64> = {}; put(&mut m[0], 1);",
        "let mut m: Map<i64, i64> = {}; put(&mut m, { m[1] = 3; 1 });",
        "let mut m: Map<i64, i64> = {}; put();",
    ] {
        let source =
            format!("fn put(m: &mut Map<i64, i64>, k: i64) {{ m[k] = 3; }} fn main() {{ {body} }}");
        refused(&source, "SPX-P106", &["&mut m", "let mut next"]);
    }
}

#[test]
fn map_writeback_refuses_incomplete_inputs_and_result_shadowing() {
    for source in [
        "fn put(m: &mut Map<i64, i64>) { m[1] = 1;",
        "fn put(m: &mut Map<i64, i64>) { m[1] = 1; } fn main() { put(&mut ); }",
        "fn put(m: &mut Map<i64, i64>) { m[1] = 1; } fn main() { put(&mut m]; }",
        "fn put(m: &mut Map<i64, i64>) -> i64 { return m[1] }",
    ] {
        assert!(!refusals(source).is_empty(), "{source}");
    }
    refused(
        "fn read(m: &mut Map<i64, i64>) -> i64 { m[1] = 2; 2 } fn main() { let mut m: Map<i64, i64> = {}; let m = read(&mut m); }",
        "SPX-P106",
        &["&mut m", "let mut next"],
    );
}
