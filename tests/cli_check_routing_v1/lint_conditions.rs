//! SPX-LINT016: a condition with only one possible value.
use super::*;

/// Every line that ends in `//!` has one finding and no other line has any.
const CONDITIONS: &str = r#"module p.n016;
@id("limit") fn limit() -> i64 { 5 }
@id("a") fn a(n: i64, m: i64, u: usize, f: f64, b: u8, s: borrow str) -> i64 {
    if n != 1 || n != 2 { return 1; } //!
    if n > 10 && n < 5 { return 1; } //!
    if n < n { return 1; } //!
    if u >= 0usize { return 1; } //!
    if b <= 255u8 { return 1; } //!
    if n > 3 && m > 2 && n < 2 { return 1; } //!
    if !(n > 3 || n <= 3) { return 1; } //!
    if n >= -3 || n < -3 { return 1; } //!
    if n != 1 && n != 2 { return 1; }
    if n > 5 || n < 10 && m == 2 { return 1; }
    if f == f { return 1; }
    if f != f { return 1; }
    if n + 1 > n { return 1; }
    if n > limit() && n < 3 { return 1; }
    if n > m && n < m { return 1; }
    if true { return 1; }
    if s == str"a" { return 1; }
    0
}
@id("w") fn w(u: usize) -> i64 {
    let mut i = 0usize;
    while i >= 0usize { i += 1usize; } //!
    while i > 5usize && i < 3usize { i += 1usize; } //!
    while true { i += 1usize; if i > 5usize { break; } }
    while i < u { i += 1usize; }
    loop { break; }
    0
}
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_only_conditions_with_one_value() {
    marked_findings(
        CONDITIONS,
        "SPX-LINT016",
        &["true", "false"],
        &["condition always true", "condition always false"],
    );
}
