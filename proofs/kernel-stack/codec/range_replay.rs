//! Standalone replay against the matching semaprax rlib. Compile with
//! rustc --edition=2021 --test range_replay.rs --extern semaprax=... -L dependency=...
//! Including the production module also runs its own counter and assignment tests.
pub use semaprax::{ast, hir, parse};

#[path = "../../../src/wasm/ranges.rs"]
mod ranges;

use hir::ResolvedExprKind;

#[derive(Debug, PartialEq)]
enum Decision {
    Raw(u8),
    Checked(u8),
}
use Decision::{Checked, Raw};

// Each specimen has a single chain of nested arithmetic. Record its operations
// outside in, including the candidate Wasm opcode even when the check must stay.
fn replay(ty: &str, body: &str, expected: &[Decision]) {
    let source = format!(
        "module test.ranges;\n@id(\"test.probe\") fn probe(x: {ty}) -> {ty} {{ {body} }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    );
    let program = parse(&source, "ranges.spx").unwrap();
    let program = hir::resolve(&program).unwrap();
    let function = program
        .functions
        .iter()
        .find(|f| f.name == "probe")
        .unwrap();
    let raw = ranges::cannot_fail(function);
    let mut actual = Vec::new();
    hir::function_value::walk(function, |expr| {
        if let ResolvedExprKind::Binary { op, .. } = &expr.kind {
            let code = ranges::opcode(*op, &expr.ty).unwrap();
            actual.push(if raw.contains(&expr.id) {
                Raw(code)
            } else {
                Checked(code)
            });
        }
    });
    assert_eq!(actual, expected, "{source}");
}

#[test]
fn negative_dividends_use_truncation_and_signed_remainders() {
    // The assigned divisor spans [2,3]. Write subtraction so the HIR has
    // an exact negative interval even without any unary-negation analysis.
    let prefix = "let mut d = 2; d = 3;";
    for (expression, code, limit) in [
        ("(0 - 7) / d", 0x7f, 9223372036854775805_i64),
        ("(0 - 7) % d", 0x81, 9223372036854775806_i64),
    ] {
        // Lower bounds -3 and -2 respectively. One more subtraction can fail.
        for (amount, outer) in [(limit, Raw(0x7d)), (limit + 1, Checked(0x7d))] {
            replay(
                "i64",
                &format!("{prefix} ({expression}) - {amount}"),
                &[outer, Raw(code), Raw(0x7d)],
            );
        }
    }
    // The quotient's upper bound is -2. Subtracting MIN fits only below zero.
    for (offset, outer) in [(1, Raw(0x7d)), (2, Checked(0x7d))] {
        replay(
            "i64",
            &format!("{prefix} ((0 - 7) / d + {offset}) - (-9223372036854775808)"),
            &[outer, Raw(0x7c), Raw(0x7f), Raw(0x7d)],
        );
    }
    replay(
        "i64",
        &format!("{prefix} (0 - 7) % d + 9223372036854775807"),
        &[Raw(0x7c), Raw(0x81), Raw(0x7d)],
    );
}

#[test]
fn nonpositive_divisors_retain_their_checks() {
    for (op, code) in [("/", 0x7f), ("%", 0x81)] {
        replay("i64", &format!("x {op} 0"), &[Checked(code)]);
        replay(
            "i64",
            &format!("-9223372036854775808 {op} (0 - 1)"),
            &[Checked(code), Raw(0x7d)],
        );
        replay(
            "i64",
            &format!("let mut d = 0; d = 2; x {op} d"),
            &[Checked(code)],
        );
    }
}

#[test]
fn unsigned_product_saturates_in_the_analysis_only() {
    let max = "18446744073709551615usize";
    replay("usize", &format!("{max} * 1usize"), &[Raw(0x7e)]);
    replay("usize", &format!("{max} * {max}"), &[Checked(0x7e)]);
    replay("usize", "0usize - 1usize", &[Checked(0x7d)]);
    replay(
        "usize",
        &format!("(x / 1usize) % {max} + 1usize"),
        &[Raw(0x7c), Raw(0x82), Raw(0x80)],
    );
}

#[test]
fn an_outer_decision_never_discharges_an_inner_check() {
    for (offset, outer) in [(1, Raw(0x7c)), (2, Checked(0x7c))] {
        replay(
            "i64",
            &format!("x / 2 * 2 + {offset}"),
            &[outer, Raw(0x7e), Raw(0x7f)],
        );
    }
    replay(
        "i64",
        "(x + 1) % 3 * 2",
        &[Raw(0x7e), Raw(0x81), Checked(0x7c)],
    );
    replay("i64", "(1 / 0) * 0", &[Raw(0x7e), Checked(0x7f)]);
}
