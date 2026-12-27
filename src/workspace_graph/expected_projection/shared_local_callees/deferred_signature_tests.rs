//! Exercise the old and new signature receivers inside the complete modular
//! session. Only the signature entry and primitive prefix should change.
use super::super::super::{modular_pair::selected_estimates, WORK};
use super::super::tests::{context, programs};
use super::{ordinary, Failure, Invoice};
use crate::ast::Program;
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::expected_projection::{call_carriers, dependency_identity_max};
use crate::workspace_graph::index_authored;

thread_local! {
    static PRIOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn previous_selected() -> bool {
    PRIOR.get()
}

struct Restore(bool);
impl Drop for Restore {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}
pub(in crate::workspace_graph::expected_projection) fn previous() -> impl Drop {
    Restore(PRIOR.replace(true))
}

#[test]
fn deferred_signatures_recover_complete_predecessor_and_historical_controls() {
    use sha2::{Digest, Sha256};
    let hash = |source: &str| {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
        )
    };
    let (a, change) = include_str!("record_signatures.rs")
        .split_once("// BEGIN deferred record ancestry (#3361)\n")
        .unwrap();
    let b = change
        .split_once("// END deferred record ancestry\n")
        .unwrap()
        .1;
    let original = format!("{a}{b}").replacen(
        "pub(super) fn previous_ordinary(",
        "pub(super) fn ordinary(",
        1,
    );
    assert_eq!(
        hash(&original),
        "d588429142af0102d9d3cde1f9c2ee50f76661efe22b19c2b44a7e6d1dc95f52"
    );
    for (current, digest) in [
        (
            include_str!("provider_tests.rs"),
            "7c9de1634108a202b3dbc21caad6049085c44cb540847664dc872c4382afaeba",
        ),
        (
            include_str!("alias_tests.rs"),
            "03ff46c58d15c6c0b6e57523a8928fa136f380aee4f261711cdcafb37ce25a1c",
        ),
    ] {
        let old = current.replace(
            "    let _prior_signatures = super::record_signatures::deferred_tests::previous();\n",
            "",
        );
        assert_eq!(hash(&old), digest);
    }
}

fn fixture(body: &str) -> [Program; 2] {
    let source = format!(
        r#"module local.shapes;
use function @id("provider.remote") from provider as remote;
@id("leaf") record Leaf {{ @id("leaf.x") x:i64, }}
{body}
@id("main") fn main()->i64 {{0}}
"#
    );
    let [_, provider] = programs();
    [crate::parse(&source, "local.spx").unwrap(), provider]
}

const MIXED: &str = r#"
@id("mixed") fn mixed(a:i64,b:Leaf,c:bool)->i64 { if c {a} else {b.x} }
@id("use_mixed") fn use_mixed(b:Leaf)->i64 { mixed(0,b,true) }
"#;
const RECORD: &str = r#"
@id("pass") fn pass(v:Leaf)->Leaf {v}
@id("use_pass") fn use_pass(b:Leaf)->Leaf {pass(b)}
"#;

#[test]
fn deferred_signatures_keep_work_boundaries_for_plain_mixed_and_invalid_inputs() {
    for (body, expected) in [
        (r#"@id("zero") fn zero()->i64 {0}"#, true),
        (
            r#"@id("many") fn many(a:i64,b:borrow Slice<u8>,c:bool)->i64 {a}"#,
            true,
        ),
        (r#"@id("generic") fn generic<T>(x:T)->T {x}"#, false),
        (MIXED, true),
        (RECORD, true),
        (&MIXED.replace("c:bool", "c:Missing"), false),
        (&MIXED.replace("b:Leaf", "b:Missing"), false),
        (&RECORD.replace("->Leaf", "->Missing"), false),
    ] {
        let p = fixture(body);
        let index = index_authored(&p).unwrap();
        let ctx = context(&p, &index);
        let run = |prior: bool, units| {
            let _guard = prior.then(previous);
            let invoice = Invoice::acquire().unwrap();
            invoice.work(WORK - units).unwrap();
            ordinary(ctx, &p[0].functions[0], &invoice)
        };
        // Query the independent receiver for the first successful work
        // allowance. This includes alias lengths and every record field.
        let (mut low, mut high) = (0, WORK);
        while low < high {
            let mid = low + (high - low) / 2;
            if run(true, mid) == Err(Failure::Work) {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        for prior in [true, false] {
            let receipt = |limit| {
                let _guard = prior.then(previous);
                with_limit_usage_refusal(limit, || {
                    measure(|| {
                        let outcome = Invoice::acquire()
                            .and_then(|invoice| ordinary(ctx, &p[0].functions[0], &invoice));
                        if outcome == Err(Failure::Physical) {
                            assert!(!reserve_active_required(0));
                        }
                        outcome
                    })
                })
            };
            let ((result, heap), refused, paid, first) = receipt(usize::MAX);
            assert_eq!(result, Ok(expected));
            assert_eq!(heap, Default::default());
            assert!(!refused && first.is_none() && paid > 0);
            for limit in [paid, paid - 1, 0] {
                let ((result, heap), refused, used, first) = receipt(limit);
                assert_eq!(heap, Default::default());
                assert_eq!((refused, first.is_some()), (limit < paid, limit < paid));
                if limit == paid {
                    assert_eq!((result, used), (Ok(expected), paid));
                } else {
                    assert_eq!(result, Err(Failure::Physical));
                }
            }
            assert_eq!(run(prior, low), Ok(expected));
            if low > 0 {
                assert_eq!(run(prior, low - 1), Err(Failure::Work));
            }
        }
    }
}

#[test]
fn deferred_signatures_price_both_arms_exact_short_sticky_and_through_drop() {
    let dense = ["helper(1)", "other(2)"].repeat(10).join("+");
    let plain = |calls: &str| {
        format!(
            r#"
@id("helper") fn helper(x:i64)->i64{{x}}
@id("other") fn other(x:i64)->i64{{x}}
@id("caller") fn caller()->i64{{{calls}}}
"#
        )
    };
    for (label, body, slots) in [
        ("cold", plain("helper(1)"), 1),
        ("dense", plain(&dense), 20),
        ("mixed", MIXED.to_owned(), 1),
        ("record", RECORD.to_owned(), 1),
        ("miss", MIXED.replace("b:Leaf", "b:Missing"), 0),
    ] {
        let p = fixture(&body);
        let index = index_authored(&p).unwrap();
        let ctx = context(&p, &index);
        let maximum = dependency_identity_max(&p[0], &index, &p).unwrap();
        let run = |prior: bool| {
            let _guard = prior.then(previous);
            let costs = [true, false].map(|imports| {
                let read = |limit| {
                    with_limit_usage_refusal(limit, || {
                        measure(|| {
                            let outcome = call_carriers::count_modular(ctx, imports);
                            if outcome.is_err() {
                                assert!(!reserve_active_required(0));
                            }
                            outcome.ok().map(|(data, local)| {
                                assert_eq!(local.slots, slots, "{label}");
                                (
                                    (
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
                assert!(!refused && first.is_none() && paid > 0);
                assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
                let value = value.unwrap();
                assert_eq!(value.1, paid);
                for limit in [paid, paid - 1, paid / 2, 0] {
                    let ((observed, heap), refused, used, first) = read(limit);
                    let ok = limit == paid;
                    assert_eq!(observed, ok.then_some(value));
                    assert_eq!((refused, first.is_some()), (!ok, !ok));
                    assert!(used <= limit && !heap.invalid && heap.live == 0);
                    assert_eq!(heap.allocated, heap.freed);
                }
                value
            });
            let ((pair, heap), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
                measure(|| {
                    selected_estimates(&p[0], &index, &p, Some(maximum), 6, true, None).unwrap()
                })
            });
            assert!(!refused && first.is_none() && !heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            (costs, [pair.0, pair.1], paid, heap)
        };
        let (old, before, prior_paid, prior_heap) = run(true);
        let (new, after, paid, heap) = run(false);
        assert_eq!(prior_heap, heap);
        assert_eq!(prior_paid + new[0].1 + new[1].1, paid + old[0].1 + old[1].1);
        for (arm, (a, b)) in before.into_iter().zip(after).enumerate() {
            assert_eq!(old[arm].0, new[arm].0);
            let (prior, now) = (old[arm].1, new[arm].1);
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
            if matches!(label, "cold" | "dense") {
                assert!(now < prior);
            }
            if label == "record" {
                assert!(now > prior);
            }
            eprintln!("OPT3361 {label} arm={arm} prior={prior} now={now} pair={prior_paid}->{paid} hir={}->{} heap={heap:?}", a.retained_hir,b.retained_hir);
        }
    }
}
