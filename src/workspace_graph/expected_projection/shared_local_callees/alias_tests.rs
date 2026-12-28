//! Run both arms of the actual modular census and paired forecast. The old
//! selector takes the complete scan without any filter payments or probes.
use super::tests::{context, programs, SOURCE};
use super::*;
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::expected_projection::{call_carriers, dependency_identity_max};
use std::cell::Cell;

thread_local! {
    static PRIOR: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn previous() -> bool {
    PRIOR.get()
}

struct Prior(bool);
impl Drop for Prior {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}

fn fixture(count: usize) -> [Program; 2] {
    let mut p = programs();
    let calls = ["helper(1)", "other(2)"].repeat(10).join("+");
    let source = SOURCE.replace("remote(0)+helper(1)+helper(2)", &calls);
    p[0] = crate::parse(&source, "modular.spx").unwrap();
    // Distinct spellings with the same folded key. No probabilistic win.
    for i in 1..count {
        let mut alias = p[0].module_uses[0].clone();
        alias.alias = format!("z{i:04}");
        p[0].module_uses.push(alias);
    }
    p
}

#[test]
fn alias_filter_prices_cold_and_dense_both_complete_forecasts_through_drop() {
    let _prior_signatures = super::record_signatures::deferred_tests::previous();
    let _before_provider = super::provider_tests::select_previous(true);
    // The independently frozen constructor preserves the previous layout.
    assert_eq!(
        std::mem::size_of::<Session<'_, '_>>(),
        std::mem::size_of::<record_before::Session<'_, '_>>()
    );
    assert_eq!(
        std::mem::size_of::<Option<Session<'_, '_>>>(),
        std::mem::size_of::<Option<record_before::Session<'_, '_>>>()
    );
    for count in [1, 7, 8, 64] {
        let p = fixture(count);
        let index = crate::workspace_graph::index_authored(&p).unwrap();
        let ctx = context(&p, &index);
        let maximum = dependency_identity_max(ctx.program, &index, &p).unwrap();
        let run = |prior| {
            let _guard = Prior(PRIOR.replace(prior));
            let charges = [true, false].map(|imports| {
                let read = |limit| {
                    with_limit_usage_refusal(limit, || {
                        measure(|| {
                            let outcome = call_carriers::count_modular(ctx, imports);
                            let result = outcome.ok().map(|(proof, local)| {
                                assert_eq!(local.slots, 20);
                                (
                                    proof.bytes,
                                    proof.roots,
                                    (
                                        proof.retained,
                                        proof.current_retained,
                                        proof.retention_closed,
                                    ),
                                    local.bytes,
                                )
                            });
                            if result.is_none() {
                                assert!(!reserve_active_required(0));
                            }
                            result
                        })
                    })
                };
                let ((value, heap), refused, paid, first) = read(usize::MAX);
                assert!(!refused && first.is_none() && paid > 0);
                assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
                let value = value.unwrap();
                assert_eq!(value.3, paid);
                for (limit, success) in [
                    (paid, true),
                    (paid - 1, false),
                    (paid / 2, false),
                    (0, false),
                ] {
                    let ((observed, heap), refused, used, first) = read(limit);
                    assert_eq!(observed, success.then_some(value));
                    assert_eq!((refused, first.is_some()), (!success, !success));
                    assert!(used <= limit && !heap.invalid && heap.live == 0);
                    assert_eq!(heap.allocated, heap.freed);
                }
                value
            });
            let ((pair, heap), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
                measure(|| {
                    super::super::modular_pair::selected_estimates(
                        ctx.program,
                        &index,
                        &p,
                        Some(maximum),
                        6,
                        true,
                        None,
                    )
                    .unwrap()
                })
            });
            assert!(!refused && first.is_none() && !heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            (charges, [pair.0, pair.1], paid, heap)
        };
        let (old, before, prior_paid, prior_heap) = run(true);
        let (new, after, paid, heap) = run(false);
        assert_eq!(prior_heap, heap);
        assert_eq!(prior_paid + new[0].3 + new[1].3, paid + old[0].3 + old[1].3);
        for (i, (a, b)) in before.into_iter().zip(after).enumerate() {
            let (bytes, roots, retained, old_fee) = old[i];
            let new_fee = new[i].3;
            assert_eq!(new[i], (bytes, roots, retained, new_fee));
            assert_eq!(a.retained_hir + new_fee, b.retained_hir + old_fee);
            assert_eq!(
                a.retained_clone_and_hir + new_fee,
                b.retained_clone_and_hir + old_fee
            );
            assert_eq!(a.raw_clone_and_hir + new_fee, b.raw_clone_and_hir + old_fee);
            assert_eq!(a.retained_scratch, b.retained_scratch);
            assert_eq!(a.synthetic_ast, b.synthetic_ast);
            assert_eq!(a.transient_import_clone, b.transient_import_clone);
            assert_eq!(a.runtime, b.runtime);
            assert_eq!(new_fee < old_fee, count >= 8);
            eprintln!("OPT3344 aliases={count} arm={i} prior={old_fee} now={new_fee} pair={prior_paid}->{paid} heap={heap:?}");
        }
    }
}

#[test]
fn alias_filter_collisions_hits_partial_scans_and_work_refusal() {
    let _prior_signatures = super::record_signatures::deferred_tests::previous();
    for name in ["helper", "main", "héllo", "hxxxxx", ""] {
        let mut p = fixture(12);
        p[0].module_uses[11].alias = name.into();
        let index = crate::workspace_graph::index_authored(&p).unwrap();
        let ctx = context(&p, &index);
        let mut function = p[0].functions[0].clone();
        function.name = name.into();
        let invoice = Invoice::acquire_with::<()>().unwrap();
        let mut filter = Aliases::default();
        assert!(!unaliased::<true>(ctx, &function, &invoice, &mut filter).unwrap());
        assert_eq!((filter.base, filter.bits), (0, 0));
        assert!(unaliased::<true>(ctx, &p[0].functions[1], &invoice, &mut filter).unwrap());
        assert_ne!(filter.bits & bit(name), 0);
        assert!(!unaliased::<false>(ctx, &function, &invoice, &mut filter).unwrap());
        assert_eq!(bit("hxxxxx"), bit("helper"));
        assert_eq!(bit("héllo"), bit("helper"));
        for imports in [false, true] {
            let (_, local) = call_carriers::count_modular(ctx, imports).unwrap();
            let expected = match name {
                "main" => 0,
                "helper" => 10,
                _ => 20,
            };
            assert_eq!(local.slots, expected);
        }
    }

    let p = fixture(12);
    let index = crate::workspace_graph::index_authored(&p).unwrap();
    let ctx = context(&p, &index);
    let owner = &p[0].functions[2];
    let target = &p[0].functions[0];
    let mut session = None;
    Session::observe(&mut session, ctx, owner, target, 1).unwrap();
    let before = Session::checkpoint(&session);
    assert_eq!(before, 1);
    let held = session.as_ref().unwrap();
    assert!(held.aliases.base > 0 && held.aliases.bits & bit("other") == 0);
    assert_eq!(held.invoice.work(super::super::WORK), Err(Failure::Work));
    Session::observe(&mut session, ctx, owner, &p[0].functions[1], 1).unwrap();
    Session::rollback(&mut session, before).unwrap();
    assert_eq!(Session::finish(session, ctx).unwrap().slots, 0);
}

#[test]
fn alias_filter_exact_work_boundary_and_excluded_session() {
    let _prior_signatures = super::record_signatures::deferred_tests::previous();
    let mut p = fixture(12);
    {
        let index = crate::workspace_graph::index_authored(&p).unwrap();
        let ctx = context(&p, &index);
        let target = &p[0].functions[0];
        let units: usize = p[0]
            .module_uses
            .iter()
            .map(|u| u.alias.len() + target.name.len() + 1)
            .sum();
        let mut built = Aliases::default();
        let invoice = Invoice::acquire_with::<()>().unwrap();
        assert!(unaliased::<true>(ctx, target, &invoice, &mut built).unwrap());
        assert_eq!(built.bits & bit(&target.name), 0);
        for short in [false, true] {
            for filtered in [false, true] {
                let invoice = Invoice::acquire_with::<()>().unwrap();
                invoice
                    .work(super::super::WORK - units + usize::from(short))
                    .unwrap();
                let mut cold = Aliases::default();
                let aliases = if filtered { &mut built } else { &mut cold };
                let result = unaliased::<false>(ctx, target, &invoice, aliases);
                assert_eq!(result, if short { Err(Failure::Work) } else { Ok(true) });
                assert_eq!(invoice.work(1), Err(Failure::Work));
            }
        }
        let mut partial = Aliases::default();
        let invoice = Invoice::acquire_with::<()>().unwrap();
        invoice.work(super::super::WORK - units + 1).unwrap();
        assert_eq!(
            unaliased::<true>(ctx, target, &invoice, &mut partial),
            Err(Failure::Work)
        );
        assert_eq!((partial.bits, partial.base), (0, 0));
    }
    while p[0].functions.len() <= MAX_HEADERS {
        let mut next = p[0].functions[0].clone();
        next.name = format!("more{}", p[0].functions.len());
        next.stable_id = next.name.clone();
        p[0].functions.push(next);
    }
    let index = crate::workspace_graph::index_authored(&p).unwrap();
    let ctx = context(&p, &index);
    let mut session = None;
    Session::observe(&mut session, ctx, &p[0].functions[2], &p[0].functions[0], 1).unwrap();
    assert!(session.as_ref().unwrap().excluded);
    assert_eq!(session.as_ref().unwrap().aliases.base, 0);
    assert_eq!(Session::finish(session, ctx).unwrap().slots, 0);
}

// Exact 65b541265 source at the existing constructor inverse's input.
// Its independent SHA-256 assertion authenticates the complete restored file.
pub(super) fn previous_source(current: &str) -> String {
    use sha2::{Digest, Sha256};
    let reverted = super::provider_tests::previous_source(current);
    let current = reverted.as_str();
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(current.as_bytes()))
        ),
        "8806a73d2e9c033f53de7ab7aec38f0e6d40816a1c6165cf64e85c8645d516d8"
    );
    let mut previous = current.to_owned();
    for (start,end,original) in [
        (15923,15981,""),
        (15238,15915,""),
        (14832,14904,""),
        (12753,13249,""),
        (12698,12724,""),
        (12587,12620,"fn unaliased(\n"),
        (9415,9461,"            if target.arity == arity {\n"),
        (9232,9276,"                held.target = Some(CheckedFunction {\n                    function: target,\n                    arity: target.params.len(),\n                });\n"),
        (9099,9161,"                    || !unaliased(context, target, &held.invoice)?\n"),
        (8803,8893,"            if !matches!(&held.target, Some(checked) if std::ptr::eq(checked.function, target)) {\n"),
        (8747,8789,"                held.owner = Some(CheckedFunction {\n                    function: owner,\n                    arity: owner.params.len(),\n                });\n"),
        (8615,8676,"                    || !unaliased(context, owner, &held.invoice)?\n"),
        (8385,8473,"            if !matches!(&held.owner, Some(checked) if std::ptr::eq(checked.function, owner)) {\n"),
        (5737,5796,""),
        (2272,4002,""),
        (1164,1253,"    owner: Option<CheckedFunction<'p>>,\n    target: Option<CheckedFunction<'p>>,\n"),
        (807,975,""),
        (449,805,"struct CheckedFunction<'p> {\n    function: &'p Function,\n    arity: usize,\n"),
    ] {
        previous.replace_range(start..end,original);
    }
    previous
}
