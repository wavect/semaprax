//! SPX-LINT017: contracts that promise nothing or that no call meets.
use super::*;

/// Every line that ends in `//!` has one finding and no other line has any.
const CONTRACTS: &str = r#"module p.n017;
@id("ok") fn ok(n: i64) -> bool { n > 0 }
@id("a") fn a(n: i64, m: i64) -> i64
    requires n > 5
    requires m > 0
    requires n < 3 //!
    requires m < 9
    ensures n >= 0 //!
    ensures ok(m) //!
    ensures result > n
    ensures result == result
{ n - 100 }
@id("b") fn b(n: i64, s: borrow str, v: own Vec<i64>) -> i64
    requires n >= 0 && n <= 5
    requires n != 3
    requires n > m0() || n == 0
    ensures string_len(string_from_str(s)) > 0
    ensures m0() == 3
{ n }
@id("m0") fn m0() -> i64 { 3 }
@id("c") fn c(n: i64) -> i64
    requires n < n //!
{ n }
@id("d") fn d(n: i64) -> i64
    requires false
{ n }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_only_contracts_that_say_nothing() {
    marked_findings(
        CONTRACTS,
        "SPX-LINT017",
        &["ensures", "requires"],
        &["ensures says nothing", "requires says nothing"],
    );
}
