use super::*;
use crate::ast::Expr;
use crate::bounded_output::{active_refused, with_limit_usage_refusal};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::{
    constructor_failure::receiving::Receiver, import_validation, index_authored, index_modules,
    reserve_builder_structure, MAX_BUILDER_BYTES,
};
use projection::{borrowed_leaf::Input, CoreProviderProofs};

fn fixture(steps: usize) -> [Program; 2] {
    let source = format!(
        r#"module imported.app;
use function @id("helper") from imported.provider as increment;
@id("app.main") fn main()->i64 {{let mut n=1; {} increment(n)}}"#,
        "n=n+1;".repeat(steps)
    );
    let provider = r#"module imported.provider;
@id("helper") fn helper(value:i64)->i64 requires value>=0 ensures result>=0 {value+1}"#;
    [
        crate::parse(&source, "caller.spx").unwrap(),
        crate::parse(provider, "provider.spx").unwrap(),
    ]
}

// Independent of StructuralCost. Walk both immutable trees in positional order
// and compare every expression address, including statement and call operands.
fn same_tree(source: &Expr, view: &Expr) -> usize {
    assert!(std::ptr::eq(source, view));
    let mut count = 1;
    let mut children = view.children();
    for child in source.children() {
        count += same_tree(child, children.next().unwrap());
    }
    assert!(children.next().is_none());
    count
}

#[test]
fn borrowed_peak_pays_only_the_new_controls_and_keeps_real_expressions_through_drop() {
    for steps in [0, 32] {
        let programs = fixture(steps);
        let authored = index_authored(&programs).unwrap();
        let modules = index_modules(&programs).unwrap();
        let caller = &programs[0];
        let count = 4 + 3 * steps; // block, initial literal, call and read, then three per addition
        let body = &caller.functions[0].body;
        assert_eq!(same_tree(body, body), count);
        let observe = |current, warm| {
            let ((peak, heap), refused, paid, first) =
                with_limit_usage_refusal(MAX_BUILDER_BYTES, || {
                    let run = || {
                        let registry = LayoutRegistry::new(&programs, &authored);
                        import_validation::validate_uses_with_registry(
                            &programs,
                            &modules,
                            &authored,
                            Some(&registry),
                        )
                        .unwrap();
                        let mut core = CoreProviderProofs::new(&authored, &programs).unwrap();
                        let mut owner = Receiver::acquire().unwrap();
                        let mut peak = 0;
                        if current {
                            charge(
                                caller, &authored, &programs, &mut peak, &registry, true, &mut core,
                            )
                            .unwrap();
                        } else {
                            super::super::charge_uncached_synthetic_ast_core(
                                caller,
                                &authored,
                                &programs,
                                &mut peak,
                                Some(&registry),
                                &mut core,
                            )
                            .unwrap();
                        }
                        let input = typed::construct_selected_core(
                            caller, &authored, &programs, &registry, &mut core, true, &mut owner,
                        )
                        .unwrap();
                        assert!(matches!(&input, Input::Borrowed(_)));
                        let source = input.source();
                        let function = source.functions().iter().next().unwrap();
                        assert_eq!(same_tree(body, &function.body), count);
                        let (resolved, _) = crate::hir::identity_resolution::resolve_source(
                            source,
                            None,
                            reserve_builder_structure,
                        )
                        .unwrap();
                        crate::hir::validate(&resolved).unwrap();
                        crate::cleanup_plan::validate_program(&resolved).unwrap();
                        drop(resolved);
                        assert_eq!(same_tree(body, &function.body), count);
                        drop(input);
                        assert_eq!(same_tree(body, &caller.functions[0].body), count);
                        peak
                    };
                    if warm {
                        (run(), Default::default())
                    } else {
                        measure(run)
                    }
                });
            assert!(!refused && first.is_none() && !heap.invalid);
            assert_eq!(heap.live, 0);
            assert_eq!(heap.allocated, heap.freed);
            (peak, paid, heap)
        };
        // Exclude one-time compiler initialization from both observations.
        observe(false, true);
        let old = observe(false, false);
        let new = observe(true, false);
        let gross = count * size_of::<Expr>();
        assert_eq!(old.0 - new.0, gross);
        let controls = ENTRY + 32 * WORD + 64 + 2 * 16 * WORD;
        assert_eq!(old.1 + controls, new.1 + gross);
        assert_eq!(new.2, old.2);
        if steps > 0 {
            assert!(new.1 < old.1);
        }
        eprintln!(
            "OPT3388 steps={steps} gross={gross} proof={controls} before={old:?} after={new:?}"
        );
    }
}

#[test]
fn borrowed_peak_exact_short_sticky_and_mixed_watermarks() {
    let programs = fixture(32);
    let authored = index_authored(&programs).unwrap();
    let run = |limit, prior, uncached| {
        with_limit_usage_refusal(limit, || {
            let registry = LayoutRegistry::new(&programs, &authored);
            let mut core = CoreProviderProofs::new(&authored, &programs).unwrap();
            let mut peak = prior;
            let accepted = charge(
                &programs[0],
                &authored,
                &programs,
                &mut peak,
                &registry,
                uncached,
                &mut core,
            )
            .is_ok();
            if !accepted {
                assert!(active_refused() && !reserve_active_required(0));
                assert_eq!(peak, prior);
            }
            (accepted, peak)
        })
    };
    let ((ok, peak), failed, exact, first) = run(MAX_BUILDER_BYTES, 0, true);
    assert!(ok && !failed && first.is_none() && peak > 0);
    assert_eq!(run(exact, 0, true), ((true, peak), false, exact, None));
    let (result, failed, used, first) = run(exact - 1, 0, true);
    assert!(failed && result == (false, 0));
    assert_eq!(used + peak, exact);
    let first = first.unwrap();
    assert_eq!((first.requested, first.remaining), (peak, peak - 1));
    for prior in [1, peak - 1, peak, peak + 1] {
        assert_eq!(
            run(exact, prior, true),
            (
                (true, prior.max(peak)),
                false,
                exact - prior.min(peak),
                None
            )
        );
    }
    let ((ok, full), failed, _, first) = run(MAX_BUILDER_BYTES, peak, false);
    assert!(ok && !failed && first.is_none());
    assert_eq!(full, peak + (4 + 3 * 32) * size_of::<Expr>());
    assert_eq!(run(exact, full, true).0, (true, full));

    // The provider uses the existing no-import leaf route. Both orders pay
    // all controls but only the largest peak, including a zero-delta step.
    let leaf = projection::borrowed_leaf::ast_peak(&programs[1]).unwrap();
    let mixed = |order: [usize; 2]| {
        with_limit_usage_refusal(MAX_BUILDER_BYTES, || {
            let registry = LayoutRegistry::new(&programs, &authored);
            let mut core = CoreProviderProofs::new(&authored, &programs).unwrap();
            let mut prior = 0;
            for index in order {
                charge(
                    &programs[index],
                    &authored,
                    &programs,
                    &mut prior,
                    &registry,
                    true,
                    &mut core,
                )
                .unwrap();
            }
            prior
        })
    };
    let expected = (
        peak.max(leaf),
        false,
        exact + ENTRY + leaf.saturating_sub(peak),
        None,
    );
    assert_eq!(mixed([0, 1]), expected);
    assert_eq!(mixed([1, 0]), expected);
}

#[test]
fn borrowed_peak_funds_misses_and_declines_ambiguous_or_writable_inputs() {
    let mut programs = fixture(0);
    let item = programs[0].module_uses[0].clone();
    let probe = |programs: &[Program]| {
        let (ok, failed, paid, first) = with_limit_usage_refusal(MAX_BUILDER_BYTES, || {
            pay(ENTRY).unwrap();
            eligible(&programs[0], programs).unwrap()
        });
        assert!(!failed && first.is_none() && paid > ENTRY);
        let (result, failed, _, first) = with_limit_usage_refusal(paid - 1, || {
            pay(ENTRY).unwrap();
            eligible(&programs[0], programs)
        });
        assert!(result.is_err() && failed && first.is_some());
        ok
    };
    assert!(probe(&programs));
    let mut other = item.clone();
    other.alias = "second".into();
    programs[0].module_uses.push(other);
    assert!(!probe(&programs));
    programs[0].module_uses[1].alias.clone_from(&item.alias);
    programs[0].module_uses[1].persistent_id = "other".into();
    assert!(!probe(&programs));
    programs[0].module_uses.truncate(1);
    for id in ["std.collections.vec.get", "std.mem.box.new"] {
        programs[0].module_uses[0].persistent_id = id.into();
        assert!(!probe(&programs));
    }
    programs[0].module_uses[0] = item;
    programs[1] = crate::parse(
        r#"module imported.provider;
@id("row") record Row { @id("row.x") x:i64, } requires x>=0
@id("helper") fn helper(value:i64)->i64 {value+1}"#,
        "provider.spx",
    )
    .unwrap();
    assert!(!probe(&programs));
}
