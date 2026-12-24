//! SPX-LINT021: replaced values, equal branches and repeated conditions.
use super::*;

const REPEATS: &str = r#"module p.n021;
@id("f") fn f(n: i64) -> i64 { n * 2 }
@id("a") fn a(n: i64) -> i64 {
    let mut t = f(n); //!
    t = f(n + 1); //!
    t = 3;
    t
}
@id("b") fn b(n: i64) -> i64 {
    let mut t = 0;
    t = f(n);
    t = f(t);
    if n > 3 { t = 7; }
    t += 1;
    t
}
@id("c") fn c(n: i64) -> i64 {
    let mut t = 0;
    while n > t {
        t = f(n);
        if t > 9 { break; }
        t = n;
    }
    t
}
@id("d") fn d(n: i64) -> i64 { if n > 0 { f(n) } else { f(n) } } //!
@id("e") fn e(n: i64) -> i64 {
    if n < 0 { 1 }
    else if n > 5 { 2 }
    else if n < 0 { 3 } //!
    else { 4 }
}
@id("g") fn g(n: i64) -> i64 {
    let mut t = 0;
    if n < 0 { t = 1; } else if n > 5 { t = 2; }
    if n < 0 { }
    if n < 0 { t += 1; }
    t
}
@id("h") fn h(s: string) -> i64 { match s { "a" => 1, "b" => 1, _ => 1, } }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_only_lost_and_repeated_code() {
    marked_findings(
        REPEATS,
        "SPX-LINT021",
        &["branches", "condition", "replaced"],
        &["equal branches", "repeated condition", "replaced value"],
    );
}
