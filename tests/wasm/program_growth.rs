//! Build work stays proportional to the number of functions (#2966).
//!
//! Phases once searched every function or type for each lookup, and scanned the
//! whole program again for each function. These counts need no clock. This test
//! lives here because this test image already carries the audited allocation
//! observer.

use std::fmt::Write as _;

/// Every function calls the one before it and owns a record of its own type.
fn program(functions: usize) -> semaprax::hir::ResolvedProgram {
    let mut source = "module test.growth;\n".to_owned();
    for i in 0..functions {
        let previous = match i {
            0 => "n".to_owned(),
            _ => format!("f{}(n)", i - 1),
        };
        writeln!(
            source,
            "@id(\"r{i}\")\nrecord R{i} {{ @id(\"r{i}.a\") a: i64, @id(\"r{i}.b\") b: string }}\n\
             @id(\"f{i}\")\nfn f{i}(n: i64) -> i64 {{\n    let r = R{i} {{ a: {previous}, b: \"x\" }};\n    \
             r.a + string_len(r.b)\n}}"
        )
        .unwrap();
    }
    writeln!(
        source,
        "@id(\"main\")\nfn main() -> i64 {{ f{}(1) }}",
        functions - 1
    )
    .unwrap();
    let program = semaprax::check(&source, "growth.spx").unwrap();
    semaprax::hir::resolve(&program).unwrap()
}

/// Lookup comparisons and allocations of one phase, per function.
fn work<T>(functions: usize, phase: impl FnOnce() -> T) -> [usize; 2] {
    let before = semaprax::program_lookup_steps();
    let (_, metrics) = crate::test_allocation_observer::measure_with_capacity(1 << 22, phase);
    assert!(!metrics.invalid);
    let steps = usize::try_from(semaprax::program_lookup_steps() - before).unwrap();
    [steps / functions, metrics.allocations / functions]
}

#[test]
fn phases_do_not_search_the_program_for_every_function() {
    const SMALL: usize = 100;
    const LARGE: usize = 400;
    let phases = |functions| {
        let mut resolved = None;
        let resolving = work(functions, || resolved = Some(program(functions)));
        let resolved = resolved.unwrap();
        [
            ("resolve", resolving),
            (
                "validate",
                work(functions, || semaprax::hir::validate(&resolved).unwrap()),
            ),
            (
                "Core Wasm",
                work(functions, || {
                    semaprax::wasm::emit_resolved_module(&resolved).unwrap()
                }),
            ),
            (
                "C",
                work(functions, || {
                    semaprax::codegen::emit_hir_c(&resolved).unwrap()
                }),
            ),
        ]
    };
    for ((phase, small), (_, large)) in phases(SMALL).into_iter().zip(phases(LARGE)) {
        eprintln!("{phase}: {small:?} to {large:?} steps and allocations per function");
        // Four times the functions. A binary search needs two more steps.
        for (small, large) in small.into_iter().zip(large) {
            assert!(
                large * 100 <= small * 150,
                "{phase}: {small} per function grew to {large}"
            );
        }
    }
}
