//! Exercise the immediate predecessor with identical signatures, provider
//! loans and WORK. Only the suffix probe, its payments and its build differ.
use super::tests::{context, programs};
use super::{bit, suffix_bit, unaliased, Aliases, Context, Failure, Index, Invoice, Program};
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::expected_projection::{call_carriers, dependency_identity_max};
use crate::workspace_graph::index_authored;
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
    while p[0].module_uses.len() < count {
        let mut alias = p[0].module_uses[0].clone();
        alias.alias = format!("h{:04}x", p[0].module_uses.len());
        p[0].module_uses.push(alias);
    }
    p
}

#[test]
fn suffix_filter_exclusions_collisions_partial_work_and_foreign_lender() {
    let p = fixture(12);
    let index = index_authored(&p).unwrap();
    let ctx = context(&p, &index);
    let mut filter = Aliases::default();
    let target = &p[0].functions[0];
    assert_eq!(target.name, "helper");
    let units: usize = p[0]
        .module_uses
        .iter()
        .map(|u| u.alias.len() + 1 + target.name.len())
        .sum();
    let fresh = || Invoice::acquire_with::<()>().unwrap();
    let build =
        |invoice: &Invoice, filter: &mut Aliases| unaliased::<true>(ctx, target, invoice, filter);
    let invoice = fresh();
    invoice.work(super::super::WORK - units + 1).unwrap();
    assert_eq!(build(&invoice, &mut filter), Err(Failure::Work));
    assert_eq!((filter.base, filter.bits, filter.suffix), (0, 0, 0));
    let run = |limit| {
        with_limit_usage_refusal(limit, || {
            let invoice = fresh();
            let mut pending = Aliases::default();
            (build(&invoice, &mut pending), pending)
        })
    };
    let ((ok, _), refused, paid, _) = run(usize::MAX);
    assert!(!refused && ok == Ok(true));
    let ((short, partial), refused, _, first) = run(paid - 1);
    assert!(refused && first.is_some());
    assert_eq!(short, Err(Failure::Physical));
    assert_eq!((partial.base, partial.bits, partial.suffix), (0, 0, 0));
    let mut late = target.clone();
    late.name = "h0011x".into();
    assert!(!unaliased::<true>(ctx, &late, &fresh(), &mut filter).unwrap());
    assert_eq!((filter.base, filter.bits, filter.suffix), (0, 0, 0));
    assert!(build(&fresh(), &mut filter).unwrap());
    assert_ne!(filter.bits & bit("helper"), 0);
    assert_eq!(filter.suffix & suffix_bit("helper"), 0);
    for name in ["helper", "h0000x", "h0011x"] {
        let mut function = target.clone();
        function.name = name.into();
        assert_ne!(filter.bits & bit(name), 0);
        let possible = filter.suffix & suffix_bit(name) != 0;
        assert_eq!(possible, name != "helper");
        let costs = [true, false].map(|prior| {
            let _guard = Prior(PRIOR.replace(prior));
            let invoice = fresh();
            invoice.work(super::super::WORK - units).unwrap();
            let start = invoice.bytes();
            let answer = unaliased::<false>(ctx, &function, &invoice, &mut filter);
            assert_eq!(answer, Ok(name != "h0011x"));
            let fee = invoice.bytes() - start;
            assert_eq!(invoice.work(1), Err(Failure::Work));
            let short = fresh();
            short.work(super::super::WORK - units + 1).unwrap();
            assert_eq!(
                unaliased::<false>(ctx, &function, &short, &mut filter),
                Err(Failure::Work)
            );
            fee
        });
        assert_eq!(costs[1] < costs[0], !possible);
    }
    let lender = fresh();
    let (result, _, _, _) = with_limit_usage_refusal(usize::MAX, || {
        unaliased::<false>(ctx, target, &lender, &mut filter)
    });
    assert_eq!(result, Err(Failure::Foreign));
}

// Return the two local proof invoices and the two complete mode-six HIR
// estimates. Every assertion compares the same Program loans in both arms.
fn compare(
    p: &[Program],
    index: &Index<'_>,
    program: &Program,
    boundaries: bool,
) -> [[usize; 4]; 2] {
    let ctx = Context {
        program,
        authored: index,
        programs: p,
    };
    let maximum = dependency_identity_max(program, index, p).unwrap();
    let run = |prior| {
        let _guard = Prior(PRIOR.replace(prior));
        let costs = [true, false].map(|imports| {
            // The paired route for import-free modules never constructs
            // this session. Keep its actual HIR in the totals below.
            if program.module_uses.is_empty() {
                return None;
            }
            let read = |limit| {
                with_limit_usage_refusal(limit, || {
                    measure(|| {
                        let outcome = call_carriers::count_modular(ctx, imports);
                        if outcome.is_err() {
                            assert!(!reserve_active_required(0));
                        }
                        outcome.ok().map(|(data, local)| {
                            (
                                (
                                    local.slots,
                                    data.bytes,
                                    data.roots,
                                    data.retained,
                                    data.current_retained,
                                    data.retention_closed,
                                ),
                                local.bytes,
                            )
                        })
                    })
                })
            };
            let ((value, heap), refused, paid, first) = read(usize::MAX);
            assert!(!refused && first.is_none() && !heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            let value = value.unwrap();
            assert_eq!(value.1, paid);
            if boundaries {
                assert!(paid > 0);
                for limit in [paid, paid - 1, paid / 2, 0] {
                    let ((observed, heap), refused, used, first) = read(limit);
                    let ok = limit == paid;
                    assert_eq!(observed, ok.then_some(value));
                    assert_eq!((refused, first.is_some()), (!ok, !ok));
                    assert!(used <= limit && !heap.invalid && heap.live == 0);
                    assert_eq!(heap.allocated, heap.freed);
                }
            }
            Some((value, heap))
        });
        let ((pair, heap), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                super::super::modular_pair::selected_estimates(
                    program,
                    index,
                    p,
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
        (costs, [pair.0, pair.1], paid, heap)
    };
    let (old, before, prior_paid, prior_heap) = run(true);
    let (new, after, paid, heap) = run(false);
    assert_eq!(prior_heap, heap);
    let mut rows = [[0; 4]; 2];
    let mut old_sum = 0usize;
    let mut new_sum = 0usize;
    for (arm, (a, b)) in before.into_iter().zip(after).enumerate() {
        let (prior, now) = match (&old[arm], &new[arm]) {
            (Some(((before_proof, prior), old_heap)), Some(((after_proof, now), new_heap))) => {
                assert_eq!(old_heap, new_heap);
                assert_eq!(before_proof, after_proof);
                (*prior, *now)
            }
            (None, None) => (0, 0),
            _ => panic!("changed modular selection"),
        };
        old_sum += prior;
        new_sum += now;
        assert_eq!(a.retained_hir + now, b.retained_hir + prior);
        assert_eq!(
            a.retained_clone_and_hir + now,
            b.retained_clone_and_hir + prior
        );
        assert_eq!(a.raw_clone_and_hir + now, b.raw_clone_and_hir + prior);
        assert_eq!(a.retained_scratch, b.retained_scratch);
        assert_eq!(a.synthetic_ast, b.synthetic_ast);
        assert_eq!(a.transient_import_clone, b.transient_import_clone);
        assert_eq!(a.runtime, b.runtime);
        rows[arm] = [prior, now, a.retained_hir, b.retained_hir];
        eprintln!("OPT3373 module={} aliases={} arm={arm} prior={prior} now={now} hir={}->{} pair={prior_paid}->{paid} heap={heap:?}",program.module,program.module_uses.len(),a.retained_hir,b.retained_hir);
    }
    assert_eq!(prior_paid + new_sum, paid + old_sum);
    rows
}

#[test]
fn suffix_filter_cold_exact_short_and_through_drop() {
    for count in [1, 7, 8, 28] {
        let p = fixture(count);
        let index = index_authored(&p).unwrap();
        for [prior, now, _, _] in compare(&p, &index, &p[0], true) {
            if count < 8 {
                assert_eq!(prior, now);
            } else {
                assert!(now < prior);
            }
        }
    }
    let mut p = fixture(8);
    // Cold build with no extra exclusion. Disclose the loss.
    p[0].module_uses[1].alias = "h0000r".into();
    let index = index_authored(&p).unwrap();
    for [prior, now, _, _] in compare(&p, &index, &p[0], true) {
        assert!(now > prior);
    }
}

#[test]
fn suffix_filter_normalizer_full_and_retained_through_drop() {
    // Module order and logical paths from forecast-f1da761a0. These are
    // isolated forecasts, not admission, validation or execution evidence.
    let mut p = Vec::new();
    for (directory, module, file) in [
        ("data-json-dec", "data.json.dec", "dec"),
        ("data-json-doc", "data.json.doc", "doc"),
        ("data-json-utf8", "data.json.utf8", "utf8"),
        ("data-ndjson", "data.ndjson", "ndjson"),
        ("io-lines", "io.lines", "lines"),
        ("io", "io", "io"),
    ] {
        let file_path = format!("std/{directory}/src/{file}.spx");
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file_path),
        )
        .unwrap();
        p.push(crate::parse(&text, format!("dependencies/std.{module}/0.1.0/{file}.spx")).unwrap());
    }
    for file in ["app", "batch", "enrichment", "limits", "record", "tests"] {
        let path = format!("src/{file}.spx");
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples/catalog-normalizer-project")
                .join(&path),
        )
        .unwrap();
        p.push(crate::parse(&text, path).unwrap());
    }
    let index = index_authored(&p).unwrap();
    let mut totals = [[0usize; 4]; 2];
    for program in &p {
        for (total, row) in totals.iter_mut().zip(compare(&p, &index, program, false)) {
            for (slot, value) in total.iter_mut().zip(row) {
                *slot += value;
            }
        }
    }
    for (arm, [prior, now, old_hir, new_hir]) in totals.into_iter().enumerate() {
        eprintln!(
            "OPT3373 normalizer arm={arm} modular_prior={prior} modular_now={now} hir={old_hir}->{new_hir}"
        );
        assert!(now < prior && new_hir < old_hir);
    }
}
