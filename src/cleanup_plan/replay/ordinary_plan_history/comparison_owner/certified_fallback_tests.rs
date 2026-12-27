//! Two paths schedule exactly one comparison, with a fresh left singleton.
use super::*;
use crate::workflow_profile::plan_comparison::{Binding, Capture, Site};
use sha2::{Digest, Sha256};

#[test]
fn certified_right_fallback_counts_physical_visits_without_billing_certified_skips() {
    let program = crate::cleanup_plan::replay::ordinary_plan_history::tests::program();
    let function = &program.functions[0];
    // After two equal singleton observations, each exhausted segment is
    // visited once. The tail has no segment and an unequal length ends early.
    for (shape, heads, empty, tails, certified, foreign, terminal) in [
        ("foreign", 1, 2, 0, 0, 1, 1),
        ("shared", 0, 2, 0, 1, 0, 1),
        ("empty", 0, 1, 0, 0, 1, 0),
        ("tail", 0, 1, 1, 0, 0, 1),
        ("exhausted", 0, 0, 0, 0, 0, 0),
    ] {
        let (mut actual, _) = fixture(1, 1, shape == "shared", 0);
        actual.paths.truncate(2);
        let right = &mut actual.paths[1].history;
        right.tail.clear();
        match shape {
            "empty" => actual.arena[right.previous.unwrap()].items.clear(),
            "tail" => {
                right.previous = None;
                right.tail.push(observation(0, true));
            }
            "exhausted" => right.previous = None,
            "shared" | "foreign" => {}
            _ => unreachable!(),
        }
        let mut expected = Vec::new();
        for present in [true, terminal == 1] {
            let items: Vec<_> = present.then(|| observation(0, true)).into_iter().collect();
            expected.push(SkeletonPath {
                observations: items.into(),
                terminal: SkeletonTerminal::Success,
            });
        }
        expected.sort();

        frontiers::prepare();
        frontiers::reset_swaps();
        pair_scope_census::reset();
        let capture = Capture::begin(Binding::caller_labelled(
            shape,
            Sha256::digest(include_bytes!("certified_fallback_tests.rs")).into(),
        ))
        .unwrap();
        let (result, refused, _, _) = with_limit_usage_refusal(usize::MAX, || {
            let mut budget = ReplayBudget::with_skeleton_limit(MAX_REPLAY_WORK_UNITS);
            paid!(
                &mut budget,
                function,
                COMPARE_CALL_CONTROLS,
                "certified fallback comparison"
            )?;
            compare(function, &mut budget, actual, &expected)
        });
        let report = capture.finish().unwrap();
        let (rows, lost) = pair_scope_census::finish();
        let _ = frontiers::finish();
        assert!(!refused && result.is_ok(), "{shape}: {result:?}");
        assert_eq!((lost, rows.len()), (0, 1));
        assert!(rows[0].complete);
        assert!(report.counts_complete && report.detail_complete && !report.overflow);
        assert_eq!(report.counts.succeeded, 1);
        for (site, count) in [
            (Site::PairPrepared, 1),
            (Site::LeftHead, 1),
            (Site::RightHead, heads),
            (Site::EmptySegment, empty),
            (Site::RightTailSome, tails),
            (Site::RightExhausted, 1),
            (Site::TerminalCompared, terminal),
            (Site::CertifiedViewAdmitted, foreign),
            (Site::IdentityDetectorAdmitted, certified + foreign),
            (Site::CertifiedRhsAdmitted, certified),
            (Site::CertifiedFirstAdmitted, certified),
            (Site::IdentityHit, certified),
        ] {
            assert_eq!(report.counts.at(site), count, "{shape}: {site:?}");
        }
        for site in [
            Site::RightHead,
            Site::EmptySegment,
            Site::RightTailSome,
            Site::RightExhausted,
        ] {
            assert_eq!(report.counts.admitted_bytes[site as usize], 0);
        }
    }
}
