//! SPX-LINT018: a loop or a recursion that nothing brings to an end.
use super::*;

/// Every line that ends in `//!` has one finding and no other line has any.
const ENDLESS: &str = r#"module p.n018;
permit { process.args.read }
@id("g") fn g(n: i64) -> i64 { n }
@id("e") fn e(n: i64) -> i64 uses { process.args.read } { n }
@id("a") fn a(n: i64) -> i64 uses { process.args.read } {
    let mut i = 0;
    let mut t = 0;
    while i < n { t += 1; } //!
    while i < n { t += g(t); } //!
    while i < n { //!
        let mut j = 0;
        while j < 3 { t += 1; } //!
    }
    while g(i) < n { t += 1; } //!
    while i < n { i += 1; }
    while i < n { t += 1; if t > 9 { break; } }
    while i < n { t += e(t); }
    while i < n { let mut j = 0; while j < 3 { j += 1; i += 1; } }
    while e(i) < n { t += 1; }
    for k in 0..n { t += 1; }
    for ch in "abc" { t += 1; }
    while i + t < n { t += 1; }
    t
}
@id("r") fn r(n: i64) -> i64 { if n == 0 { 0 } else { 1 + r(n) } } //!
@id("s") fn s(n: i64, m: i64) -> i64 { if n == 0 { 0 } else { s(m, n) } }
@id("u") fn u(n: i64) -> i64 uses { process.args.read } { if n == 0 { 0 } else { u(n) } }
@id("q") fn q(n: i64) -> i64 { if n == 0 { 0 } else { q(n - 1) } }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_only_loops_and_recursion_without_progress() {
    marked_findings(
        ENDLESS,
        "SPX-LINT018",
        &["loop", "recursion"],
        &["endless loop", "endless recursion"],
    );
}

/// A declared measure decides, also where the arguments differ in text or the
/// body changes a name of the condition. An unknown difference stays silent.
const MEASURED: &str = r#"module p.n018;
@id("a") fn a(i: i64) -> i64 decreases i { if i == 0 { 0 } else { a(i + 0 * i + 1 - 1) } } //!
@id("b") fn b(i: i64) -> i64 decreases i { if i == 0 { 0 } else { b(i) } } //!
@id("c") fn c(i: i64) -> i64 decreases i { if i == 0 { 0 } else { c(i + 2) } } //!
@id("d") fn d(i: i64) -> i64 decreases i { if i == 0 { 0 } else { d(i - 1) } }
@id("e") fn e(i: i64, n: i64) -> i64 decreases n - i { if i >= n { 0 } else { e(i + 1, n) } }
@id("f") fn f(i: i64, n: i64) -> i64 decreases n - i { if i >= n { 0 } else { f(i + 1, n + 1) } } //!
@id("g") fn g(i: i64) -> i64 decreases i { if i == 0 { 0 } else { let j = i - 1; g(j) } }
@id("h") fn h(i: i64) -> i64 decreases i { if i == 0 { 0 } else { h(i / 2) } }
@id("k") fn k(i: usize) -> i64 decreases i as i64 { if i == 0usize { 0 } else { k(i + 1usize) } } //!
@id("l") fn l(n: i64) -> i64 {
    let mut i = 0;
    let mut t = 0;
    while i < n decreases n - i { i += 1; }
    while i < n decreases n { i += 1; } //!
    while i < n decreases i { t += i; i += 1; } //!
    while i < n decreases n - i { if t > 9 { i += 1; } t += 1; }
    while i < n decreases n - i { t = i; i = t + 1; }
    while i < n decreases n - i { t = i; i = t; } //!
    while i < n decreases n - i { i += 1; if t > 9 { break; } }
    t
}
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_uses_the_declared_measure_instead_of_the_text() {
    marked_findings(
        MEASURED,
        "SPX-LINT018",
        &["loop", "recursion"],
        &["endless loop", "endless recursion"],
    );
    let root = fixture();
    let rows = lint_rows(&root, MEASURED);
    let endless = rows.iter().filter(|row| row["code"] == "SPX-LINT018");
    let messages: Vec<_> = endless
        .map(|row| row["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        messages[0],
        "the measure `i` of `a` stays the same in this call"
    );
    assert_eq!(
        messages[2],
        "the measure `i` of `c` grows by 2 in this call"
    );
    assert_eq!(
        messages[6],
        "the measure `i` of this loop grows by 1 in each iteration"
    );
    fs::remove_dir_all(root).unwrap();
}

/// Calls in a cycle are judged by the sum of their changes. The first cycle
/// keeps the measure; the others lower it, or have a member without one.
const CYCLES: &str = r#"module p.n018;
@id("a") fn even(n: i64) -> i64 decreases n { if n <= 0 { 1 } else { odd(n) } } //!
@id("b") fn odd(n: i64) -> i64 decreases n { if n <= 0 { 0 } else { even(n) } }
@id("c") fn c(n: i64) -> i64 decreases n { if n <= 0 { 1 } else { d(n - 1) } }
@id("d") fn d(n: i64) -> i64 decreases n { if n <= 0 { 0 } else { c(n - 1) } }
@id("e") fn e(n: i64) -> i64 decreases n { if n <= 0 { 1 } else { f(n) } }
@id("f") fn f(n: i64) -> i64 decreases n { if n <= 0 { 0 } else { e(n - 1) } }
@id("g") fn g(n: i64) -> i64 decreases n { if n <= 0 { 1 } else { h(n) } }
@id("h") fn h(n: i64) -> i64 { if n <= 0 { 0 } else { g(n) } }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_a_cycle_of_calls_that_keeps_the_measure() {
    marked_findings(
        CYCLES,
        "SPX-LINT018",
        &["recursion"],
        &["endless recursion"],
    );
    let root = fixture();
    let rows = lint_rows(&root, CYCLES);
    let cycle = rows.iter().find(|row| row["code"] == "SPX-LINT018");
    assert_eq!(
        cycle.unwrap()["message"],
        "the measure of `odd` stays the same in this call from `even`, \
         and around the cycle `even` -> `odd` -> `even` it stays the same"
    );
    fs::remove_dir_all(root).unwrap();
}
