//! Physical scratch reuse does not change retained proof ownership or authority.
use super::*;
use crate::bounded_output;

fn count(function: &ResolvedFunction) -> usize {
    candidate_count(function).unwrap().unwrap()
}

fn metadata(function: &ResolvedFunction) -> usize {
    count(function) * (std::mem::size_of::<usize>() + std::mem::size_of::<u8>())
}

fn larger_proof(function: &ResolvedFunction) -> ResolvedFunction {
    let mut larger = function.clone();
    let body = larger.body;
    let id = ExpressionId::from_owned(format!("{}-larger", body.id.as_str()));
    let mut endpoint = larger.loan_plan.endpoints[0].clone();
    endpoint.point.expression = id.clone();
    larger.loan_plan.endpoints.push(endpoint);
    larger.body = ResolvedExpr {
        id,
        ty: body.ty.clone(),
        ownership: body.ownership,
        span: body.span,
        kind: E::Unary {
            op: crate::ast::UnaryOp::Neg,
            value: Box::new(body),
        },
    };
    larger
}

#[test]
fn reused_census_allocates_once_and_preserves_legacy_receipts_and_proof() {
    let function = tests::function();
    let expected = retained_function_loan_bytes(&function).unwrap();
    let wire = crate::cache_codec::encode(&function.loan_plan).unwrap();
    let legacy_metadata =
        inventory_count(&function).unwrap().unwrap() * std::mem::size_of::<usize>();
    let metadata = metadata(&function);
    let (legacy, overflow, debit) = bounded_output::with_limit_usage(2 * legacy_metadata, || {
        [
            retained_function_loan_bytes(&function),
            retained_function_loan_bytes(&function),
        ]
    });
    assert!(legacy.into_iter().all(|value| value.unwrap() == expected));
    assert!(!overflow);
    assert_eq!(debit, 2 * legacy_metadata);
    let mut scratch = RetentionScratch::default();
    let (retained, overflow, debit) = bounded_output::with_limit_usage(metadata, || {
        let first = scratch.measure(&function)?;
        let backing = scratch.keys.as_ptr();
        for _ in 0..200 {
            assert_eq!(scratch.measure(&function)?, first);
            assert_eq!(
                scratch.keys.as_ptr(),
                backing,
                "reuse the actual allocation"
            );
        }
        Ok::<_, Vec<Diagnostic>>(first)
    });
    assert_eq!(retained.unwrap(), expected);
    assert!(!overflow);
    assert_eq!(debit, metadata);
    assert_eq!(
        crate::cache_codec::encode(&function.loan_plan).unwrap(),
        wire
    );
}

#[test]
fn scratch_growth_reserves_the_whole_new_carrier_and_refuses_one_short() {
    let small = tests::function();
    let larger = larger_proof(&small);
    let expected = retained_function_loan_bytes(&larger).unwrap();
    let small_count = count(&small);
    let large_count = count(&larger);
    assert_eq!(large_count, small_count + 1);
    let bytes = metadata(&small) + metadata(&larger);
    for limit in [bytes, bytes - 1] {
        let mut scratch = RetentionScratch::default();
        let (value, overflow, debit, refusal) =
            bounded_output::with_limit_usage_refusal(limit, || {
                scratch.measure(&small)?;
                scratch.measure(&larger)
            });
        if limit == bytes {
            assert_eq!(value.unwrap(), expected);
            assert!(!overflow);
            assert_eq!(debit, bytes);
        } else {
            let errors = value.unwrap_err();
            assert_eq!(errors[0].code, "SPX-G171");
            assert!(overflow);
            assert_eq!(
                refusal.unwrap().stage,
                Some(bounded_output::ReservationStage::RetainedLoanScratch)
            );
            // The refused replacement allocates no keys. Since 74d6ff96d the
            // exhausted formatter's default-limit message is borrowed static
            // text with no help, so the diagnostic adds no ledger debit.
            assert!(matches!(
                errors[0].message,
                std::borrow::Cow::Borrowed(
                    "Workspace Semantic Graph `builder_bytes` exceeds 134217728"
                )
            ));
            assert_eq!(errors[0].help, None);
            assert_eq!(debit, metadata(&small));
        }
    }
}

#[test]
fn prior_function_keys_never_exclude_independent_or_foreign_proof_storage() {
    let first = tests::function();
    let mut next = tests::function();
    let foreign = first.loan_plan.loans[0].site.clone();
    let key = foreign.shared_allocation_key().unwrap();
    next.loan_plan.loans[0].site = foreign;
    let expected = retained_function_loan_bytes(&next).unwrap();
    let wire = crate::cache_codec::encode(&next.loan_plan).unwrap();
    let mut scratch = RetentionScratch::default();
    scratch.measure(&first).unwrap();
    assert!(scratch.keys.binary_search(&key).is_ok());
    assert_eq!(scratch.measure(&next).unwrap(), expected);
    assert!(scratch.keys.binary_search(&key).is_err());
    assert_eq!(crate::cache_codec::encode(&next.loan_plan).unwrap(), wire);
}

#[test]
fn scratch_uncertain_inventory_keeps_full_charge_and_missing_backing_refuses() {
    let mut function = tests::function();
    let full = retained_loan_plan_bytes(&function.loan_plan).unwrap();
    let mut scratch = RetentionScratch::default();
    scratch.measure(&function).unwrap();
    for _ in 0..crate::cache_codec::MAX_DEPTH {
        let body = function.body;
        function.body = ResolvedExpr {
            id: body.id.clone(),
            ty: body.ty.clone(),
            ownership: body.ownership,
            span: body.span,
            kind: E::Unary {
                op: crate::ast::UnaryOp::Neg,
                value: Box::new(body),
            },
        };
    }
    assert_eq!(scratch.measure(&function).unwrap(), full);
    assert!(scratch.keys.is_empty());
    let (identity, overflow, _) = bounded_output::with_limit_usage(0, || {
        ExpressionId::from_owned("missing-backing".to_owned())
    });
    assert!(overflow);
    function.body.id = identity;
    assert_eq!(scratch.measure(&function).unwrap_err()[0].code, "SPX-G171");
    assert!(scratch.keys.is_empty());
}

#[test]
fn prepared_module_census_avoids_intermediate_allocations_at_exact_limits() {
    let small = tests::function();
    let large = larger_proof(&small);
    let expected = [
        retained_function_loan_bytes(&small).unwrap(),
        retained_function_loan_bytes(&large).unwrap(),
    ];
    let wires =
        [&small, &large].map(|function| crate::cache_codec::encode(&function.loan_plan).unwrap());
    let maximum = metadata(&large);
    let mut scratch = RetentionScratch::default();
    let (result, overflow, debit) = bounded_output::with_limit_usage(maximum, || {
        scratch.prepare([&small, &large].into_iter())?;
        let pointer = scratch.keys.as_ptr();
        for (function, expected) in [&small, &large].into_iter().zip(expected) {
            assert_eq!(scratch.measure(function)?, expected);
            assert_eq!(scratch.keys.as_ptr(), pointer);
        }
        Ok::<_, Vec<Diagnostic>>(())
    });
    result.unwrap();
    assert!(!overflow);
    assert_eq!(debit, maximum);
    assert_eq!(
        [&small, &large]
            .map(|function| { crate::cache_codec::encode(&function.loan_plan).unwrap() }),
        wires
    );
    let mut scratch = RetentionScratch::default();
    let (refused, overflow, _) = bounded_output::with_limit_usage(maximum - 1, || {
        scratch.prepare([&small, &large].into_iter())
    });
    assert_eq!(refused.unwrap_err()[0].code, "SPX-G171");
    assert!(overflow);
    assert_eq!(scratch.keys.capacity(), 0, "refuse before allocation");
    let mut scratch = RetentionScratch::default();
    let (legacy, overflow, debit) = bounded_output::with_limit_usage(usize::MAX, || {
        scratch.measure(&small)?;
        scratch.measure(&large)
    });
    assert_eq!(legacy.unwrap(), expected[1]);
    assert!(!overflow);
    assert_eq!(debit, maximum + metadata(&small));
}

#[test]
fn generic_instances_reuse_one_scratch_and_refuse_one_short() {
    let program = crate::parse(
        r#"
module generic.scratch;
@id("generic.consume") fn consume(text: string) -> i64 { 0 }
@id("generic.keep") fn keep<T>(value: T) -> T {
    let owned = "scratch";
    let view = string_as_str(owned);
    let observed_length = str_len_bytes(view);
    let consumed_status = consume(owned);
    value
}
@id("generic.main") fn main() -> i64 {
    let number = keep<i64>(1);
    if keep<bool>(true) { number } else { 0 }
}
"#,
        std::path::Path::new("generic-scratch.spx"),
    )
    .unwrap();
    let resolved = crate::hir::resolve(&program).unwrap();
    crate::hir::validate(&resolved).unwrap();
    let instances = resolved.function_instances;
    assert_eq!(instances.len(), 2);
    assert!(instances
        .iter()
        .all(|instance| !instance.function.loan_plan.loans.is_empty()));
    let programs = vec![program];
    let authored = super::super::index_authored(&programs).unwrap();
    let wires = instances
        .iter()
        .map(|instance| crate::cache_codec::encode(&instance.function.loan_plan).unwrap())
        .collect::<Vec<_>>();

    let (reused, overflow, exact) = bounded_output::with_limit_usage(usize::MAX, || {
        let mut scratch = RetentionScratch::default();
        super::super::owned_generics::retain_module_instances(
            &programs[0],
            &programs,
            &authored,
            instances.clone(),
            Some(&mut scratch),
        )
    });
    assert!(!overflow);
    let (retained, imported) = reused.unwrap();
    assert_eq!(retained.len(), 2);
    assert!(imported.is_empty());
    assert_eq!(
        retained
            .iter()
            .map(|instance| crate::cache_codec::encode(&instance.function.loan_plan).unwrap())
            .collect::<Vec<_>>(),
        wires
    );

    let (separate, overflow, separate_debit) = bounded_output::with_limit_usage(usize::MAX, || {
        for instance in &instances {
            let mut scratch = RetentionScratch::default();
            super::super::owned_generics::retain_module_instances(
                &programs[0],
                &programs,
                &authored,
                vec![instance.clone()],
                Some(&mut scratch),
            )?;
        }
        Ok::<_, Vec<Diagnostic>>(())
    });
    separate.unwrap();
    assert!(!overflow);
    assert!(
        exact < separate_debit,
        "one compact instance pass reuses its retained census scratch"
    );

    let (exact_result, overflow, debit) = bounded_output::with_limit_usage(exact, || {
        let mut scratch = RetentionScratch::default();
        super::super::owned_generics::retain_module_instances(
            &programs[0],
            &programs,
            &authored,
            instances.clone(),
            Some(&mut scratch),
        )
    });
    assert!(exact_result.is_ok());
    assert!(!overflow);
    assert_eq!(debit, exact);

    let (one_short, overflow, _) = bounded_output::with_limit_usage(exact - 1, || {
        let mut scratch = RetentionScratch::default();
        super::super::owned_generics::retain_module_instances(
            &programs[0],
            &programs,
            &authored,
            instances.clone(),
            Some(&mut scratch),
        )
    });
    assert_eq!(one_short.unwrap_err()[0].code, "SPX-G171");
    assert!(overflow);
}

#[test]
fn candidate_intersection_does_not_allocate_for_unreferenced_hir_identities() {
    let function = tests::function();
    let mut wide = function.clone();
    let E::Block { statements, .. } = &mut wide.body.kind else {
        panic!("body");
    };
    let statement = statements[0].clone();
    for index in 0..2500 {
        let mut extra = statement.clone();
        let crate::hir::ResolvedStatement::Let { value, .. } = &mut extra else {
            panic!("fixture first let");
        };
        value.id = ExpressionId::from_owned(format!("unreferenced-wide-{index}"));
        statements.push(extra);
    }
    let mut full_hir_count = 0;
    visit_function(&wide, &mut |_| {
        full_hir_count += 1;
        Ok(())
    })
    .unwrap_or_else(|_| panic!("wide shallow fixture"));
    assert!(full_hir_count > crate::loan_plan::MAX_LOAN_ENDPOINTS_V1);
    assert!(
        inventory_count(&wide).unwrap().is_none(),
        "legacy bounded receipt still falls back"
    );
    let candidate_count = count(&wide);
    assert!(full_hir_count > candidate_count * 2);
    assert_eq!(candidate_count, count(&function));
    let expected = inventory_bytes(&wide, &mut Vec::new()).unwrap();
    let proof = crate::cache_codec::encode(&wide.loan_plan).unwrap();
    let mut scratch = RetentionScratch::default();
    let (result, overflow, debit) =
        bounded_output::with_limit_usage(metadata(&wide), || scratch.measure(&wide));
    assert_eq!(result.unwrap(), expected);
    assert!(!overflow);
    assert_eq!(debit, metadata(&wide));
    assert_eq!(scratch.keys.capacity(), candidate_count);
    assert_eq!(scratch.matched.capacity(), candidate_count);
    assert_eq!(crate::cache_codec::encode(&wide.loan_plan).unwrap(), proof);
    let mut scratch = RetentionScratch::default();
    let (result, overflow, _) =
        bounded_output::with_limit_usage(metadata(&wide) - 1, || scratch.measure(&wide));
    assert_eq!(result.unwrap_err()[0].code, "SPX-G171");
    assert!(overflow);
    assert_eq!(scratch.keys.capacity(), 0);
    assert_eq!(scratch.matched.capacity(), 0);
}

#[test]
fn candidate_intersection_checks_unmatched_hir_and_proof_backing_before_allocation() {
    for corrupt_proof in [false, true] {
        let mut function = tests::function();
        let (missing, overflow, _) = bounded_output::with_limit_usage(0, || {
            ExpressionId::from_owned("missing-unmatched-backing".to_owned())
        });
        assert!(overflow);
        if corrupt_proof {
            function.loan_plan.loans[0].site = missing;
        } else {
            function.body.id = missing;
        }
        let mut scratch = RetentionScratch::default();
        let (result, overflow, debit) =
            bounded_output::with_limit_usage(usize::MAX, || scratch.measure(&function));
        let errors = result.unwrap_err();
        assert_eq!(errors[0].code, "SPX-G171");
        assert!(!overflow);
        assert_eq!(
            debit,
            errors[0].message.len() + errors[0].help.as_ref().map_or(0, String::len),
            "the complete refusal message and stage help are allocated before any scratch"
        );
        assert_eq!(scratch.keys.capacity(), 0);
        assert_eq!(scratch.matched.capacity(), 0);
    }
}

#[test]
fn candidate_intersection_keeps_equal_text_distinct_full_capacity_and_exact_unmatched_debit() {
    let mut function = tests::function();
    let mut scratch = RetentionScratch::default();
    let before = scratch.measure(&function).unwrap();
    let index = function
        .loan_plan
        .endpoints
        .iter()
        .position(|endpoint| {
            scratch
                .keys
                .binary_search(&endpoint.point.expression.shared_allocation_key().unwrap())
                .is_ok()
        })
        .unwrap();
    let original = function.loan_plan.endpoints[index].point.expression.clone();
    let mut text = String::with_capacity(original.as_str().len() + 4096);
    text.push_str(original.as_str());
    let independent = ExpressionId::from_untrimmed_backing_for_test(text);
    assert_eq!(independent, original);
    assert_ne!(
        independent.shared_allocation_key(),
        original.shared_allocation_key()
    );
    let independent_key = independent.shared_allocation_key().unwrap();
    let extra = independent.shared_allocation_bytes().unwrap();
    assert!(
        extra > original.as_str().len() + 4096,
        "include retained carrier and complete String capacity"
    );
    function.loan_plan.endpoints[index].point.expression = independent;
    let wire = crate::cache_codec::encode(&function.loan_plan).unwrap();
    assert_eq!(
        retained_function_loan_bytes(&function).unwrap(),
        before + extra
    );
    // Final partitioned census reuses the existing candidate/state carriers;
    // the legacy excluding route's extra reference Vec no longer exists here.
    // Keep the full independently allocated backing charge and exact/one-short
    // allocation checks against the actual remaining two scratch carriers.
    let exact = metadata(&function);
    for limit in [exact, exact - 1] {
        let mut scratch = RetentionScratch::default();
        let (result, overflow, debit, refusal) =
            bounded_output::with_limit_usage_refusal(limit, || scratch.measure(&function));
        if limit == exact {
            assert_eq!(result.unwrap(), before + extra);
            assert!(!overflow);
            assert_eq!(debit, exact);
            assert!(scratch.keys.binary_search(&independent_key).is_err());
        } else {
            let errors = result.unwrap_err();
            assert_eq!(errors[0].code, "SPX-G171");
            assert!(overflow);
            let refusal = refusal.expect("failed complete carrier reservation");
            assert_eq!(refusal.requested, exact);
            assert_eq!(refusal.remaining, exact - 1);
            assert_eq!(
                refusal.stage,
                Some(bounded_output::ReservationStage::RetainedLoanScratch)
            );
            assert_eq!(scratch.keys.capacity(), 0);
            assert_eq!(scratch.matched.capacity(), 0);
            // 74d6ff96d: the exhausted default-limit message is borrowed static
            // text with no help, so nothing at all is materialized.
            assert!(matches!(
                errors[0].message,
                std::borrow::Cow::Borrowed(
                    "Workspace Semantic Graph `builder_bytes` exceeds 134217728"
                )
            ));
            assert_eq!(errors[0].help, None);
            assert_eq!(
                debit, 0,
                "no refusal text is materialized; the complete scratch reservation failed"
            );
        }
        assert_eq!(
            crate::cache_codec::encode(&function.loan_plan).unwrap(),
            wire
        );
    }
}

#[test]
fn distinct_candidate_prefilter_keeps_collisions_exact_without_allocating() {
    for keys in [&[0usize, 4181, 0, 4181][..], &[1usize, 2, 3, 1, 4, 2][..]] {
        let expected = keys
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let (actual, overflow, debit) =
            bounded_output::with_limit_usage(0, || distinct_keys(|| keys.iter().copied()));
        assert_eq!(actual.unwrap().unwrap().0, expected);
        assert!(!overflow);
        assert_eq!(debit, 0);
    }
    // These two distinct keys collide in the fixed bitmap. Exact comparison
    // must retain both; a bitmap hit must never grant physical sharing.
    let bucket = |key: usize| ((key as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 52) as usize;
    assert_eq!(bucket(0), bucket(4181));
    let (distinct, comparisons) = distinct_keys(|| [0usize, 4181].into_iter())
        .unwrap()
        .unwrap();
    assert_eq!((distinct, comparisons), (2, 1));
    let (distinct, comparisons) = distinct_keys(|| 0usize..512).unwrap().unwrap();
    assert_eq!(distinct, 512);
    assert_eq!(
        comparisons, 0,
        "a definitely new bucket needs no prior scan"
    );
}

#[test]
fn final_census_reuses_candidate_storage_for_independent_full_capacity_backing() {
    let mut function = tests::function();
    let original = function.loan_plan.loans[0].site.clone();
    let mut text = String::with_capacity(original.as_str().len() + 4096);
    text.push_str(original.as_str());
    let independent = ExpressionId::from_untrimmed_backing_for_test(text);
    let independent_bytes = independent.shared_allocation_bytes().unwrap();
    function.loan_plan.loans[0].site = independent.clone();
    let mut endpoint = function.loan_plan.endpoints[0].clone();
    endpoint.point.expression = independent;
    function.loan_plan.endpoints.push(endpoint);
    let expected = retained_function_loan_bytes(&function).unwrap();
    let full = retained_loan_plan_bytes(&function.loan_plan).unwrap();
    assert!(full >= independent_bytes);
    let wire = crate::cache_codec::encode(&function.loan_plan).unwrap();
    let required = metadata(&function);
    let mut scratch = RetentionScratch::default();
    let (value, overflow, debit) =
        bounded_output::with_limit_usage(required, || scratch.measure(&function));
    assert_eq!(
        value.unwrap(),
        expected,
        "independent full capacity is retained"
    );
    assert!(!overflow);
    assert_eq!(
        debit, required,
        "no unmatched-reference vector is allocated"
    );
    assert_eq!(
        crate::cache_codec::encode(&function.loan_plan).unwrap(),
        wire
    );
    let mut scratch = RetentionScratch::default();
    let (refused, overflow, _) =
        bounded_output::with_limit_usage(required - 1, || scratch.measure(&function));
    assert_eq!(refused.unwrap_err()[0].code, "SPX-G171");
    assert!(overflow);
    assert_eq!(scratch.keys.capacity(), 0);
}

// #3269 measures fresh endpoint vectors from identical held rows. This is
// neither an in-place conversion of a retained plan nor a new loan tariff.
mod compact_endpoints {
    use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
    use crate::loan_plan::{LoanEndpoint, LoanId, LoanProgramPoint};
    use crate::test_allocation_observer::{current_metrics, measure, Metrics};
    use std::mem::{size_of, size_of_val};

    struct Packed {
        point: LoanProgramPoint,
        lengths: [u16; 4],
        ids: Box<[LoanId]>,
    }

    fn parts(row: &LoanEndpoint) -> [&[LoanId]; 4] {
        [&row.live_before, &row.starts, &row.kills, &row.live_after]
    }

    fn pay<T>(count: usize) -> Option<()> {
        reserve_active_required(count.checked_mul(size_of::<T>())?).then_some(())
    }

    fn current(row: &LoanEndpoint) -> Option<LoanEndpoint> {
        for part in parts(row) {
            pay::<LoanId>(part.len())?;
        }
        Some(row.clone())
    }

    fn pack(row: &LoanEndpoint) -> Option<Packed> {
        let segments = parts(row);
        let mut lengths = [0; 4];
        let mut total = 0usize;
        for (length, segment) in lengths.iter_mut().zip(segments) {
            *length = u16::try_from(segment.len()).ok()?;
            total = total.checked_add(segment.len())?;
        }
        pay::<LoanId>(total)?;
        let mut ids = Vec::new();
        ids.try_reserve_exact(total).ok()?;
        if ids.capacity() != total {
            return None;
        }
        for segment in segments {
            ids.extend_from_slice(segment);
        }
        Some(Packed {
            point: row.point.clone(),
            lengths,
            ids: ids.into_boxed_slice(),
        })
    }

    impl Packed {
        fn segments(&self) -> Option<[&[LoanId]; 4]> {
            let mut rest = self.ids.as_ref();
            let mut result = [&rest[..0]; 4];
            for (slot, length) in result.iter_mut().zip(self.lengths) {
                (*slot, rest) = rest.split_at_checked(usize::from(length))?;
            }
            rest.is_empty().then_some(result)
        }
    }

    // Only the fresh vector allocation and its row payloads are charged
    // here. Each source and its point identity backing stay live throughout.
    fn observe<T>(
        input: &[LoanEndpoint],
        limit: usize,
        make: fn(&LoanEndpoint) -> Option<T>,
        compare: fn(&T, &LoanEndpoint),
    ) -> Metrics {
        let ((complete, metrics), refused, paid, first) = with_limit_usage_refusal(limit, || {
            measure(|| {
                let build = || {
                    pay::<T>(input.len())?;
                    let mut output = Vec::with_capacity(input.len());
                    assert_eq!(output.capacity(), input.len());
                    for row in input {
                        output.push(make(row)?);
                    }
                    Some(output)
                };
                let Some(output) = build() else {
                    assert!(!reserve_active_required(0));
                    return false;
                };
                for (held, source) in output.iter().zip(input) {
                    compare(held, source);
                }
                assert_eq!(current_metrics().live, limit);
                drop(output);
                true
            })
        });
        assert!(!metrics.invalid);
        assert_eq!(metrics.reallocations, 0);
        assert_eq!(metrics.live, 0);
        assert_eq!(metrics.freed, metrics.allocated);
        assert_eq!(metrics.highwater, metrics.allocated);
        assert_eq!(complete, !refused);
        if let Some(first) = first {
            assert!(refused);
            assert_eq!(first.remaining, limit - paid);
            if limit == 0 {
                assert_eq!(first.requested, input.len() * size_of::<T>());
                assert_eq!(metrics.allocations, 0);
            } else {
                assert_eq!(first.requested, first.remaining + 1);
            }
            // The current arm precharges all four boxes before cloning.
            assert!(metrics.allocated <= paid);
        } else {
            assert!(complete);
            assert_eq!(paid, limit);
            assert_eq!(metrics.allocated, paid);
        }
        metrics
    }

    fn compare(label: &str, rows: &[LoanEndpoint]) {
        let payload = rows.iter().flat_map(parts).map(size_of_val).sum::<usize>();
        let current_bytes = size_of_val(rows) + payload;
        let packed_bytes = rows.len() * size_of::<Packed>() + payload;
        let check = |held: &Packed, source: &LoanEndpoint| {
            assert_eq!(held.point, source.point);
            assert_eq!(
                held.point.expression.shared_allocation_key(),
                source.point.expression.shared_allocation_key()
            );
            assert_eq!(held.segments().unwrap(), parts(source));
        };
        let same = |held: &LoanEndpoint, source: &LoanEndpoint| assert_eq!(held, source);
        let old = observe(rows, current_bytes, current, same);
        let new = observe(rows, packed_bytes, pack, check);
        let boxes = rows
            .iter()
            .flat_map(parts)
            .filter(|s| !s.is_empty())
            .count();
        let nonempty = rows
            .iter()
            .filter(|row| parts(row).iter().any(|s| !s.is_empty()))
            .count();
        assert_eq!(old.allocations, 1 + boxes);
        assert_eq!(new.allocations, 1 + nonempty);
        for (current_cap, packed_cap) in [(0, 0), (current_bytes - 1, packed_bytes - 1)] {
            observe(rows, current_cap, current, same);
            observe(rows, packed_cap, pack, check);
        }
        let old_header = size_of::<LoanEndpoint>();
        let new_header = size_of::<Packed>();
        // An optimistic necessary row count with zero conversion cost.
        // One function is limited to 4096 endpoints. The module census,
        // other live storage and any migration cost are unmeasured.
        let gap = 501_590usize - 312_721;
        assert!(old_header > new_header);
        let saving = old_header - new_header;
        assert_eq!(old.allocated - new.allocated, rows.len() * saving);
        eprintln!(
            "ENDPOINT_BACKING {label} rows={} headers={old_header}/{new_header} payload={payload} current={old:?} packed={new:?} rows_for_catalog_gap_without_overhead={}",
            rows.len(),
            gap.div_ceil(saving),
        );
    }

    #[test]
    fn exact_ordered_endpoint_backing_and_refusal_through_drop() {
        let source = r#"module endpoint.rows;
@id("rows.count") fn count(input: borrow Slice<u8>) -> usize {
    let owned = bytes_copy(input);
    let a = bytes_as_slice(owned);
    let b = bytes_as_slice(owned);
    byte_len(a) + byte_len(b)
}
@id("rows.main") fn main() -> i64 { 0 }
"#;
        let ast = crate::check(source, "endpoint-rows.spx").unwrap();
        let program = crate::hir::resolve(&ast).unwrap();
        crate::hir::validate(&program).unwrap();
        let plan = &program
            .functions
            .iter()
            .find(|f| f.id.as_str() == "rows.count")
            .unwrap()
            .loan_plan;
        let wire = crate::cache_codec::encode(plan).unwrap();
        assert!(plan.endpoints.iter().any(|row| row.live_after.len() >= 2));
        compare("resolved", &plan.endpoints);
        assert_eq!(crate::cache_codec::encode(plan).unwrap(), wire);

        // These are hostile storage inputs only. No planner accepts them
        // merely because the four sequences round-trip.
        let empty = LoanEndpoint {
            point: plan.endpoints[0].point.clone(),
            live_before: Box::new([]),
            starts: Box::new([]),
            kills: Box::new([]),
            live_after: Box::new([]),
        };
        let mixed = LoanEndpoint {
            live_before: Box::new([LoanId(7), LoanId(2), LoanId(2)]),
            starts: Box::new([LoanId(2), LoanId(7)]),
            kills: Box::new([]),
            live_after: Box::new([LoanId(7), LoanId(7)]),
            ..empty.clone()
        };
        compare("empty", std::slice::from_ref(&empty));
        compare("duplicates", &[empty, mixed.clone()]);

        let mut corrupt = pack(&mixed).unwrap();
        corrupt.lengths[2] = 1;
        assert!(corrupt.segments().is_none());
        corrupt.lengths[2] = 0;
        corrupt.lengths[3] = 1;
        assert!(corrupt.segments().is_none());

        // The segment width is checked before paying or allocating any IDs.
        // The total across segments must not wrap at the segment limit.
        let mut wide = mixed;
        wide.kills = vec![LoanId(3); usize::from(u16::MAX)].into_boxed_slice();
        compare("width", std::slice::from_ref(&wide));
        wide.kills = vec![LoanId(3); usize::from(u16::MAX) + 1].into_boxed_slice();
        let (((), metrics), refused, paid, first) =
            with_limit_usage_refusal(0, || measure(|| assert!(pack(&wide).is_none())));
        assert!(!refused && first.is_none());
        assert_eq!(paid, 0);
        assert_eq!(metrics, Metrics::default());
    }
}
