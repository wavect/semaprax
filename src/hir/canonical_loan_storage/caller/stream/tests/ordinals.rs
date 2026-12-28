//! Reconstruct invoices from independently materialized, valid fixture plans.
//! These witnesses inform only the test. The sink never sizes from attachments.
use super::*;

pub(super) fn compare(
    shape: &str,
    dense: (Metrics, usize),
    packed: (Metrics, usize),
    program: &ResolvedProgram,
) {
    use std::mem::size_of;
    let word = size_of::<usize>();
    let mut old = 0;
    let mut new = 0;
    assert!(program.function_instances.is_empty());
    for function in &program.functions {
        let plan = &function.loan_plan;
        if plan.loans.is_empty() {
            continue;
        }
        let points = plan.endpoints.len();
        old += 2 * points * size_of::<Vec<LoanId>>();
        // Two headers, four references, eight indices and eight bools.
        // Each point has one u32 backing and three u32 length operands.
        new += 18 * word + 8 + 16 * points;
        for row in &plan.endpoints {
            for ids in [&row.starts, &row.kills] {
                // Prior push pays the full next capacity on every growth.
                let mut capacity = 0;
                while capacity < ids.len() {
                    capacity = (capacity * 2).max(4);
                    old += capacity * size_of::<LoanId>();
                }
                // Checked lookups and count update, four u32s, two IDs, four bools.
                new += ids.len() * (14 * word + 24);
            }
        }
    }
    eprintln!("canonical events {shape}: dense={dense:?} packed={packed:?} old={old} new={new}");
    assert_eq!(dense.1 + new, packed.1 + old, "{shape}");
    if old == 0 {
        assert_eq!(dense, packed);
    } else {
        assert!(packed.0.allocated < dense.0.allocated, "{shape}");
        assert!(packed.0.allocations < dense.0.allocations, "{shape}");
        if shape == "one-view-assignments" {
            assert!(packed.1 < dense.1, "{shape}");
        }
    }
}

#[test]
fn ordinal_missing_extra_duplicate_and_forged_ids_keep_dense_rows_and_outcomes() {
    let program = fixture();
    for starts in [false, true] {
        for mutation in 0..5 {
            let mut forged = program.clone();
            let row = forged
                .functions
                .iter_mut()
                .flat_map(|f| f.loan_plan.endpoints.iter_mut())
                .map(|r| if starts { &mut r.starts } else { &mut r.kills })
                .find(|ids| !ids.is_empty())
                .unwrap();
            let mut ids = row.to_vec();
            match mutation {
                0 => (),
                1 => {
                    ids.pop();
                }
                2 => ids.push(ids[0]),
                3 => ids.insert(0, LoanId(u16::MAX)),
                4 => ids[0] = LoanId(u16::MAX),
                _ => unreachable!(),
            }
            *row = ids.into_boxed_slice();
            let seed = ConstructorSeed::authenticate(&forged, None).unwrap();
            let run = || {
                let (result, refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
                    prepare_with_comparison(&seed, &forged)
                });
                assert!(!refused && first.is_none() && paid > 0);
                result.unwrap()
            };
            let (prior, previous) = canonical_sink::with_dense(run);
            let (current, actual) = run();
            assert_storage(&current, &prior);
            let result = actual.finish(&forged);
            assert_eq!(result, previous.finish(&forged));
            assert_eq!(result.is_err(), mutation != 0);
        }
    }
}

#[test]
fn ordinal_last_event_is_prepaid_and_refusal_prevents_handoff() {
    let program = mixed_empty_program(true);
    let function = &program.functions[0];
    assert!(!function.loan_plan.loans.is_empty());
    let run = |limit, floor| {
        with_limit_usage_refusal(limit, || {
            assert!(bounded_output::set_active_floor(floor));
            let owner = CfgReservation::acquire().unwrap();
            let mut called = false;
            let result =
                crate::loan_plan::build_canonical(&program, function, &owner, |source, matched| {
                    assert!(source.is_some() && matched);
                    called = true;
                    Ok(())
                });
            assert_eq!(called, result.is_ok());
            if !called {
                let reason = owner.first().unwrap();
                assert!(
                    matches!(result, Err(crate::loan_plan::FundedError::Physical(r)) if r == reason)
                );
                assert_eq!(owner.reserve(0), Err(reason));
            }
            called
        })
    };
    let (called, refused, exact, first) = run(usize::MAX, 0);
    assert!(called && !refused && first.is_none());
    assert_eq!(run(exact, 0), (true, false, exact, None));
    let event = 14 * std::mem::size_of::<usize>() + 24;
    for (limit, floor) in [(exact - 1, 0), (exact, 1)] {
        let (called, refused, _, first) = run(limit, floor);
        assert!(!called && refused);
        let receipt = first.unwrap();
        assert_eq!(receipt.requested, event);
        assert_eq!(receipt.remaining, floor + event - 1);
        assert_eq!(receipt.floor, floor);
    }
}
