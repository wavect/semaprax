//! Exercise the same owner across growth, shrinkage in demand, and reuse.
use super::*;

const CALLS: [usize; 9] = [0, 64, 0, 16, 0, 128, 0, 64, 0];

pub(super) fn alternating() -> ResolvedProgram {
    use std::fmt::Write as _;
    let mut source =
        String::from("module facts.alternating;\n@id(\"leaf\") fn leaf(n:i64)->i64 { n }\n");
    for (i, &calls) in CALLS.iter().enumerate().skip(1) {
        let mut body = if calls == 0 { "7" } else { "leaf(1)" }.to_owned();
        for _ in 0..calls.checked_ilog2().unwrap_or(0) {
            body = format!("({body} + {body})");
        }
        let name = if i + 1 == CALLS.len() {
            "main".to_owned()
        } else {
            format!("step{i}")
        };
        writeln!(source, "@id(\"{name}\") fn {name}()->i64 {{ {body} }}").unwrap();
    }
    let program = crate::hir::resolve(&crate::check(&source, "alternating.spx").unwrap()).unwrap();
    assert_eq!(program.functions.len(), CALLS.len());
    program
}

fn leases(program: &ResolvedProgram) {
    let oracles = program
        .functions
        .iter()
        .map(|f| super::super::super::super::expression_facts(f).unwrap())
        .collect::<Vec<_>>();
    let ((work, metrics), failed, charged, first) =
        ledger::with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                let mut budget = ReplayBudget::new();
                let mut owner = setup(program, &mut budget);
                let mut previous = None;
                let mut largest = 0;
                for (i, function) in program.functions.iter().enumerate() {
                    let calls = CALLS[i];
                    // Include the body block as well as each call, argument and binary node.
                    let keys = if calls == 0 { 2 } else { 3 * calls };
                    {
                        let facts =
                            with_backing(function, program, &mut budget, &mut owner).unwrap();
                        let Facts::Arena(arena) = &*facts else {
                            panic!("missing arena")
                        };
                        compare_facts(arena, &oracles[i]);
                        assert_eq!(arena.len(), keys);
                        assert_eq!(arena.entries().filter(|(_, f)| f.is_some()).count(), calls);
                    }
                    let state = empty_backing(&owner, i + 1);
                    if calls <= largest && i > 0 {
                        assert_eq!(
                            previous,
                            Some(state),
                            "unexpected backing replacement at {i}"
                        );
                    }
                    largest = largest.max(calls);
                    assert!(state.1 >= keys);
                    #[cfg(sparse_candidate)]
                    assert!(state.5 >= largest);
                    previous = Some(state);
                }
                MAX_REPLAY_WORK_UNITS - budget.remaining
            })
        });
    complete(metrics);
    assert!(!failed && first.is_none() && work > 0 && charged > 0);
    println!("leases work={work} charged={charged} {metrics:?}");
}

pub(super) fn run() {
    let program = alternating();
    leases(&program);
    invocation_boundaries(&program);
    crate::cleanup_plan::replay::selected_entry::selected_scope::alternating(&program);
}
