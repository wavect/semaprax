//! Compile as a standalone rustc --test harness against the matching semaprax rlib.
//! The production range module brings its own loop and arithmetic tests too.
pub use semaprax::{ast, hir, parse};

#[path = "../../../src/wasm/ranges.rs"]
mod ranges;

use hir::ResolvedExprKind;

#[derive(Debug, PartialEq)]
enum Decision {
    Raw,
    Checked,
}
use Decision::{Checked, Raw};

// Each arithmetic expression has a distinct source span. Compare decisions in
// source order, independent of the order in which the HIR walker visits blocks.
fn replay(ty: &str, body: &str, expected: &[(&str, Decision)]) {
    let source = format!(
        "module test.bindings;\n@id(\"test.probe\") fn probe() -> {ty} {{ {body} }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    );
    let program = parse(&source, "bindings.spx").unwrap();
    let program = hir::resolve(&program).unwrap();
    let function = program
        .functions
        .iter()
        .find(|f| f.name == "probe")
        .unwrap();
    let mut raw = ranges::cannot_fail(function);
    let mut decisions = Vec::new();
    hir::function_value::walk(function, |expr| {
        if let ResolvedExprKind::Binary { op, .. } = &expr.kind {
            if ranges::opcode(*op, &expr.ty).is_some() {
                let decision = if raw.remove(&expr.id) { Raw } else { Checked };
                decisions.push((expr.span.start, expr.span.end, decision));
            }
        }
    });
    assert!(raw.is_empty(), "unexpected unchecked IDs {raw:?}: {body}");
    decisions.sort_by_key(|&(start, end, _)| (start, end));
    let actual: Vec<_> = decisions
        .into_iter()
        .map(|(start, end, decision)| (&source[start..end], decision))
        .collect();
    assert_eq!(actual, expected, "{body}");
}

#[test]
fn cycles_start_at_full_width_and_remainders_can_narrow_them() {
    replay(
        "i64",
        "let mut n = 1; n = n + 1; n * 2",
        &[("n + 1", Checked), ("n * 2", Checked)],
    );
    replay(
        "i64",
        "let mut n = 1; n = n % 8; n + 1",
        &[("n % 8", Raw), ("n + 1", Raw)],
    );
    // Neither provisional entry may be mistaken for its small initializer.
    replay(
        "usize",
        "let mut a = 1usize; let mut b = 2usize; a = b; b = a; a + b",
        &[("a + b", Checked)],
    );
}

#[test]
fn binding_depth_48_still_reaches_the_initializer() {
    // The outer addition visits its left operand at depth 1. Each binding
    // consumes one more level. No other arithmetic can prewarm the cache.
    for (count, decision) in [(47, Raw), (48, Checked)] {
        let mut body = String::from("let v0 = 1;");
        for i in 1..count {
            body.push_str(&format!(" let v{i} = v{};", i - 1));
        }
        let sum = format!("v{} + 1", count - 1);
        body.push_str(&format!(" {sum}"));
        replay("i64", &body, &[(&sum, decision)]);
    }
}

#[test]
fn only_an_unassigned_copy_of_a_single_step_counter_is_narrowed() {
    // One iteration reaches MAX. Only the pre-step copy is strictly below it.
    for (ty, suffix, max) in [("i64", "", i64::MAX as u64), ("usize", "usize", u64::MAX)] {
        let step = format!("c + 1{suffix}");
        let copy = format!("i + 1{suffix}");
        let after = format!("c + 2{suffix}");
        for (mode, extra, decision) in [
            ("", String::new(), Raw),
            ("", format!("c = {max}{suffix};"), Checked),
            ("mut ", format!("i = {max}{suffix};"), Checked),
        ] {
            let body = format!(
                "let mut c = {}{suffix}; let mut t = 0{suffix};
                 while c < {max}{suffix} {{
                     let {mode}i = c;
                     c = {step};
                     {extra}
                     t = {copy};
                 }}
                 {after}",
                max - 1
            );
            replay(
                ty,
                &body,
                &[(&step, Raw), (&copy, decision), (&after, Checked)],
            );
        }
    }
}

#[test]
fn omitting_one_real_write_would_hide_boundary_overflow() {
    // Model an incomplete inventory by resolving a second program without
    // the final store. Its decision is unsafe for the original program.
    for (ty, initial, boundary, operation) in [
        ("i64", "1", "9223372036854775807", "v + 1"),
        ("i64", "1", "-9223372036854775808", "v - 1"),
        ("usize", "1usize", "18446744073709551615usize", "v + 1usize"),
        ("usize", "1usize", "0usize", "v - 1usize"),
    ] {
        let prefix = format!("let mut v = {initial}; v = {initial};");
        replay(
            ty,
            &format!("{prefix} v = {boundary}; {operation}"),
            &[(operation, Checked)],
        );
        replay(ty, &format!("{prefix} {operation}"), &[(operation, Raw)]);
    }
}

#[test]
fn nested_write_in_an_operand_is_in_the_same_inventory() {
    replay(
        "i64",
        "let mut n = 1; let v = { n = 9223372036854775807; 0 }; n + 1",
        &[("n + 1", Checked)],
    );
}
