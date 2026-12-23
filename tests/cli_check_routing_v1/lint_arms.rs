//! SPX-LINT015: a `match` arm that the arms above it leave nothing to match.
use super::*;

/// Every line that ends in `//!` has one finding and no other line has any.
const ARMS: &str = r#"module p.n015;
@id("a") fn a(n: i64) -> i64 {
    match n {
        0..=9 => 1,
        5 => 2, //!
        3 | 7 => 3, //!
        9 | 10 => 4,
        a if a > 20 => 5,
        b if b > 30 && b < 40 => 6, //!
        c if c > 5 && c < 3 => 7, //!
        -5..=-1 => 8,
        -3 => 9, //!
        d if d % 2 == 0 => 10,
        12 => 11,
        12 => 12, //!
        _ => 13,
    }
}
@id("b") fn b(n: u8, t: bool, c: char) -> i64 {
    let x = match n { 0u8..=127u8 => 1, 128u8..=255u8 => 2, _ => 3, };
    let y = match t { true => 1, false => 2, _ => 3, };
    let z = match c { 'a' => 1, 'b' => 2, 'a' => 3, _ => 4, }; //!
    let w = match n { p if p >= 0u8 => 1, 3u8 => 2, _ => 3, }; //!
    x + y + z + w
}
@id("c") fn c(n: i64, limit: i64) -> i64 {
    match n { 5 if limit > 3 => 1, 5 => 2, a if a > limit => 3, b if b > limit => 4, 7 => 5, e => e, }
}
@id("t") fn t(n: string) -> i64 { match n { "a" | "b" => 1, "c" => 2, _ => 3, } }
@id("l") fn l(n: Option<i64>) -> i64 { if let Some(v) = n { v } else { 0 } }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_only_arms_that_nothing_can_reach() {
    marked_findings(ARMS, "SPX-LINT015", &["arm"], &["unreachable arm"]);
}
