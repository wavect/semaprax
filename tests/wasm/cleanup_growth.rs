//! Checking a function stays proportional to its control flow (#2940).
//!
//! Every comparison leaves its text temporaries live until the scope ends. The
//! planner and the independent replay once rebuilt ordered sets of all live
//! flags at each branch, so allocations per block grew with the function. The
//! count needs no clock. This test lives here because this test image already
//! carries the audited allocation observer.

use std::fmt::Write as _;

fn statements(count: usize) -> String {
    let mut body = "    let s = \"a\";\n    let mut t = 0;\n".to_owned();
    for i in 0..count {
        writeln!(body, "    if s == \"k{i}\" {{ t = {i}; }}").unwrap();
    }
    body + "    t\n"
}

fn arms(count: usize) -> String {
    let mut body = "    let s = \"a\";\n    match s {\n".to_owned();
    for i in 0..count {
        writeln!(body, "        \"k{i}\" => {i},").unwrap();
    }
    body + "        _ => 0,\n    }\n"
}

/// Allocations made while validation rebuilds and replays the cleanup plan, per
/// cleanup block. Source verification copies name scopes and is not counted.
fn allocations_per_block(body: &str) -> usize {
    let source = format!("module test.growth;\n@id(\"main\")\nfn main() -> i64\n{{\n{body}}}\n");
    let program = semaprax::check(&source, "growth.spx").unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap();
    let (result, metrics) = crate::test_allocation_observer::measure_with_capacity(1 << 20, || {
        semaprax::hir::validate(&resolved)
    });
    result.unwrap();
    assert!(!metrics.invalid);
    metrics.allocations / resolved.functions[0].cleanup_plan.blocks.len()
}

#[test]
fn planning_many_text_comparisons_does_not_revisit_every_live_flag() {
    // Four times the comparisons. The early exits of a match also make the
    // comparison of control-flow skeletons grow, so its limit is wider.
    for (shape, small, large, limit_percent) in [
        ("statements", statements(60), statements(240), 125),
        ("match arms", arms(64), arms(256), 300),
    ] {
        let small = allocations_per_block(&small);
        let large = allocations_per_block(&large);
        eprintln!("{shape}: {small} to {large} allocations per block");
        assert!(
            large * 100 < small * limit_percent,
            "{shape}: {small} allocations per block grew to {large}"
        );
    }
}

/// Allocations of source verification per statement. Every branch copies the
/// name scope, which once also held a hidden name for each earlier `if`.
fn verification_allocations(count: usize) -> usize {
    let source = format!(
        "module test.growth;\n@id(\"main\")\nfn main() -> i64\n{{\n{}}}\n",
        statements(count)
    );
    let (result, metrics) = crate::test_allocation_observer::measure_with_capacity(1 << 22, || {
        semaprax::check(&source, "growth.spx")
    });
    result.unwrap();
    assert!(!metrics.invalid);
    metrics.allocations / count
}

#[test]
fn verifying_many_if_statements_does_not_copy_a_name_for_each_earlier_one() {
    let (small, large) = (verification_allocations(60), verification_allocations(240));
    eprintln!("statements: {small} to {large} allocations per statement");
    assert!(
        large * 100 < small * 125,
        "{small} allocations per statement grew to {large}"
    );
}

/// Loops in a row that each may end early. A loop leaves by its condition or by
/// `break`; carrying both ways on separately doubled the work with every loop.
fn loops(count: usize) -> String {
    let mut body = "    let s = \"a\";\n    let mut t = 0;\n".to_owned();
    for i in 0..count {
        writeln!(
            body,
            "    loop {{ t += 1; if t > {i} {{ break; }} if s == \"k{i}\" {{ break; }} }}"
        )
        .unwrap();
    }
    body + "    t\n"
}

#[test]
fn consecutive_loops_that_break_add_to_the_work_instead_of_multiplying_it() {
    let counts = [20, 40, 80].map(|count| allocations_per_block(&loops(count)));
    eprintln!("loops: {counts:?} allocations per block");
    for pair in counts.windows(2) {
        assert!(
            pair[1] * 100 < pair[0] * 150,
            "allocations per block grew with the number of loops: {counts:?}"
        );
    }
}

/// Bytes held at most until a program with too many finalizers is refused.
fn refused_peak(count: usize) -> usize {
    let source = format!(
        "module test.growth;\n@id(\"main\")\nfn main() -> i64\n{{\n{}}}\n",
        statements(count)
    );
    let program = semaprax::check(&source, "growth.spx").unwrap();
    let (errors, metrics) = crate::test_allocation_observer::measure_with_capacity(1 << 22, || {
        semaprax::hir::resolve(&program).unwrap_err()
    });
    assert!(!metrics.invalid);
    assert_eq!(errors.first().unwrap().code, "SPX-P207");
    metrics.highwater
}

/// The program lists millions of finalizers, and is refused for them. It once
/// held them until the refusal (#2986).
#[test]
fn a_program_with_too_many_finalizers_is_refused_before_it_holds_them() {
    let peak = refused_peak(3200);
    eprintln!("{peak} bytes");
    assert!(peak < 100 << 20, "{peak} bytes");
}
