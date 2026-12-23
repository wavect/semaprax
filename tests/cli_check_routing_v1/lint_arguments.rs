//! SPX-LINT020: a literal argument that a `requires` clause refuses.
use super::*;

const ARGUMENTS: &str = r#"module p.n020;
@id("div") fn div(a: i64, b: i64) -> i64 requires b != 0 requires a >= 0 - 5 { a / b }
@id("low") fn low(a: i64, b: i64) -> i64 requires a < b { a }
@id("pos") fn pos(n: i64) -> i64 requires n > 0 && n < 10 { n }
@id("no") fn no(n: i64) -> i64 requires n > 5 requires n < 3 { n }
@id("x") fn x(n: i64) -> i64 { div(4, 0) } //!
@id("y") fn y(n: i64) -> i64 { if n > 0 { pos(-1) } else { 1 } } //!
@id("z") fn z(n: i64) -> i64 { pos(10) } //!
@id("o") fn o() -> bool { true || pos(0) == 1 }
@id("n") fn n() -> bool { false && pos(0) == 1 }
@id("i") fn i() -> i64 { if false { pos(0) } else { 1 } }
@id("g") fn g(n: i64) -> i64 { div(4, 2) + div(0, n) + low(3, 2) + pos(9) + pos(n) }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_only_arguments_that_a_contract_refuses() {
    marked_findings(
        ARGUMENTS,
        "SPX-LINT020",
        &["div", "pos"],
        &["refused argument of div", "refused argument of pos"],
    );
}
