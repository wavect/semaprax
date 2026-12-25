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
        "fn put(m: &mut Map<string, i64>) { m[\"a\"] = 1; }\nfn main() { }",
        "SPX-P002",
        &["-> Map<string, i64> { …; m }", "`let mut next = f(m);`"],
    );
    refused(
        "fn put(v: Vec<i64>) -> Vec<i64> { v.push(1); v }\nfn main() { let mut v = [1]; put(&mut v); }",
        "SPX-P002",
        &["pass the name alone", "`x = f(x);`"],
    );
}
