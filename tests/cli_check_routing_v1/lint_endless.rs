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
