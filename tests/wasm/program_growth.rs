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

/// The answer of the linear search in exactly this program.
fn first<'a>(
    program: &'a semaprax::hir::ResolvedProgram,
    id: &semaprax::hir::DeclarationId,
) -> Option<&'a semaprax::hir::ResolvedFunction> {
    program.functions.iter().find(|function| function.id == *id)
}

fn assert_exact(
    asked: &semaprax::hir::ResolvedProgram,
    names: &semaprax::hir::ResolvedProgram,
) -> u64 {
    let before = semaprax::program_lookup_steps();
    for function in &names.functions {
        let found = asked.resolve_call_target(&function.id, None);
        let expected = first(asked, &function.id);
        assert_eq!(
            found.map(std::ptr::from_ref),
            expected.map(std::ptr::from_ref),
            "{}",
            function.id
        );
    }
    semaprax::program_lookup_steps() - before
}

#[test]
fn an_index_answers_only_for_the_innermost_entered_program() {
    let outer = program(100);
    let mut inner = outer.clone();
    inner.functions.reverse();
    let small = program(3);
    let linear = assert_exact(&outer, &outer);
    let entered = semaprax::enter_program_lookup(&outer);
    let indexed = assert_exact(&outer, &outer);
    assert!(indexed * 4 < linear, "{indexed} of {linear}");
    {
        // The same identities in another order, and both programs asked.
        let _nested = semaprax::enter_program_lookup(&inner);
        assert_eq!(assert_exact(&inner, &outer), indexed);
        assert_eq!(assert_exact(&outer, &inner), linear);
    }
    {
        // A program without an index also hides the outer one.
        let _nested = semaprax::enter_program_lookup(&small);
        assert_exact(&small, &outer);
        assert_eq!(assert_exact(&outer, &outer), linear);
    }
    assert_eq!(assert_exact(&outer, &outer), indexed);
    // Guards dropped in the wrong order lose the index, not the answer.
    let nested = semaprax::enter_program_lookup(&inner);
    drop(entered);
    assert_exact(&inner, &outer);
    drop(nested);
    assert_eq!(assert_exact(&outer, &outer), linear);
}

#[test]
fn a_changed_copy_of_the_entered_program_is_searched_itself() {
    let mut original = program(100);
    let mut copy = original.clone();
    copy.functions.swap(10, 90);
    // A second function with an identity that the entered program has once.
    let mut repeated = copy.functions[50].clone();
    repeated.id = copy.functions[70].id.clone();
    copy.functions[20] = repeated;
    let entered = semaprax::enter_program_lookup(&original);
    assert_exact(&copy, &original);
    drop(entered);
    // The same object, changed between two phases.
    original.functions.swap(5, 95);
    assert_exact(&original, &copy);
    let _entered = semaprax::enter_program_lookup(&original);
    assert_exact(&original, &copy);
    let _copy = semaprax::enter_program_lookup(&copy);
    assert_exact(&copy, &original);
}

#[test]
fn validation_refuses_a_call_to_a_function_of_the_entered_program() {
    let complete = program(100);
    let mut hostile = complete.clone();
    let removed = hostile.functions.remove(40);
    let _entered = semaprax::enter_program_lookup(&complete);
    assert!(complete.resolve_call_target(&removed.id, None).is_some());
    assert!(hostile.resolve_call_target(&removed.id, None).is_none());
    assert_exact(&hostile, &complete);
    let inside = semaprax::hir::validate(&hostile).unwrap_err();
    drop(_entered);
    let outside = semaprax::hir::validate(&hostile).unwrap_err();
    assert_eq!(format!("{inside:?}"), format!("{outside:?}"));
    semaprax::hir::validate(&complete).unwrap();

    // The same with every identity still declared: the caller names a function
    // whose body a second program defines under that identity.
    let mut renamed = complete.clone();
    renamed.functions[40].id = semaprax::hir::DeclarationId::new("hostile");
    let _entered = semaprax::enter_program_lookup(&complete);
    assert!(renamed.resolve_call_target(&removed.id, None).is_none());
    semaprax::hir::validate(&renamed).unwrap_err();
}

/// One generic function of `statements` updates, read by every type argument.
fn generic_walks(statements: usize) -> usize {
    let mut source =
        "module test.generic_growth;\n@id(\"big\") fn big<T, U>(x: T, y: U, n: i64) -> i64 {\n let mut count = n;\n"
            .to_owned();
    for i in 0..statements {
        writeln!(source, " if n == {i} {{ count += string_len(\"a\"); }}").unwrap();
    }
    source += " count\n}\n@id(\"main\") fn main() -> i64 { big<i64, bool>(1, true, 2) }\n";
    let program = semaprax::check(&source, "growth.spx").unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap();
    let before = semaprax::program_lookup_steps();
    semaprax::hir::validate(&resolved).unwrap();
    usize::try_from(semaprax::program_lookup_steps() - before).unwrap()
}

/// The profile of a generic body was a walk of the whole body for each of its
/// statements (#2986).
#[test]
fn a_generic_body_is_not_walked_again_for_each_statement() {
    let (small, large) = (generic_walks(50), generic_walks(200));
    eprintln!("{small} to {large} steps");
    assert!(large <= small * 5, "{small} to {large} steps");
}
