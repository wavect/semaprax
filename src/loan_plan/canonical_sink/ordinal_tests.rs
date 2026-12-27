use super::*;

fn plan(starts: &[u16], kills: &[u16]) -> LoanPlan {
    let mut plan = LoanPlan::unresolved();
    plan.endpoints.push(LoanEndpoint {
        point: LoanProgramPoint {
            expression: ExpressionId::from_owned("join".into()),
            phase: LoanPointPhase::After,
        },
        starts: starts.iter().copied().map(LoanId).collect(),
        kills: kills.iter().copied().map(LoanId).collect(),
        live_before: Box::new([]),
        live_after: Box::new([]),
    });
    plan
}

#[test]
fn ordinal_events_keep_repeated_destinations_and_id_order() {
    for (starts, kills, expected) in [
        ([0, 1], [0, 0, 1], true),
        ([1, 0], [0, 0, 1], false),
        ([0, 0], [0, 0, 1], false),
        ([0, 1], [0, 1, 0], false),
        ([0, 1], [0, 1, 1], false),
    ] {
        let attached = plan(&starts, &kills);
        let mut counts = [0u32];
        let node = 0;
        let mut matched = true;
        for index in 0usize..2 {
            observe!(counts, attached, matched, node, index, starts, 1, %);
            for _ in 0..(2 - index) {
                observe!(counts, attached, matched, node, index, kills, KILL, /);
            }
        }
        assert_eq!(matched, expected);
        assert_eq!(counts, [2 + 3 * KILL]);
    }
}

#[test]
fn ordinal_counters_cover_loan_and_edge_bounds_even_without_an_attachment() {
    let attached = LoanPlan::unresolved();
    let mut matched = true;
    let node = 0;
    let mut counts = [0u32];
    for index in 0..MAX_LOANS_PER_FUNCTION_V1 {
        observe!(counts, attached, matched, node, index, starts, 1, %);
        for _ in 0..MAX_LOAN_EDGES_V1 {
            observe!(counts, attached, matched, node, index, kills, KILL, /);
        }
    }
    assert!(!matched);
    assert_eq!(counts[0] % KILL, 256);
    assert_eq!(counts[0] / KILL, 256 * 4096);
}
