//! Raw collector shapes and independently checked arena accessors.
use super::*;

fn bare_tails() -> ResolvedProgram {
    let source = r#"module facts.lookups;
@id("leaf") fn leaf(n:i64)->i64 { n }
@id("tiny") fn tiny()->i64 { 7 }
@id("single") fn single()->i64 { tiny() }
@id("main") fn main()->i64 { leaf(single()) }
"#;
    let mut program = crate::hir::resolve(&crate::check(source, "lookup.spx").unwrap()).unwrap();
    // Only the collector receives these roots. Their original block wrappers
    // are part of the checked source and remain in the full invocation probes.
    for f in &mut program.functions {
        let ResolvedExprKind::Block { tail, .. } = &f.body.kind else {
            panic!("block")
        };
        f.body = tail.as_ref().clone();
        let oracle = super::super::super::super::expression_facts(f).unwrap();
        let keys = if f.id.as_str() == "main" { 2 } else { 1 };
        let calls = matches!(f.id.as_str(), "single" | "main");
        assert_eq!(oracle.len(), keys);
        assert!(oracle.values().all(|v| v.is_some() == calls));
    }
    program
}

fn check_reads(program: &ResolvedProgram, label: &str) {
    use super::super::super::super::{expression_facts, with_budget};
    let missing = ExpressionId::from_owned("absent.expression".to_owned());
    let oracles = program
        .functions
        .iter()
        .map(|f| expression_facts(f).unwrap())
        .collect::<Vec<_>>();
    let ((counts, metrics), failed, charged, first) =
        ledger::with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                let mut budget = ReplayBudget::new();
                let mut calls = 0;
                let mut plain = 0;
                let mut absent = 0;
                for (function, oracle) in program.functions.iter().zip(&oracles) {
                    let Facts::Arena(arena) = with_budget(function, &mut budget).unwrap() else {
                        panic!("arena")
                    };
                    compare_facts(&arena, oracle);
                    let mut entries = arena.entries_paid(function, &mut budget).unwrap();
                    for key in oracle.keys().chain(std::iter::once(&missing)) {
                        let expected = if key == &missing {
                            assert!(!oracle.contains_key(key));
                            assert!(entries.next().is_none());
                            absent += 1;
                            None
                        } else {
                            let (observed, fact) = entries.next().unwrap();
                            assert_eq!(observed, key);
                            assert_eq!(fact.is_some(), oracle[key].is_some());
                            if fact.is_some() {
                                calls += 1;
                            } else {
                                plain += 1;
                            }
                            Some(fact)
                        };
                        for result in [
                            prefix::find(&arena, function, key, &mut budget).unwrap(),
                            prefix::find_receiving(&arena, function, key, &mut budget).unwrap(),
                            arena.fact(function, key, &mut budget).unwrap(),
                        ] {
                            match (result, expected) {
                                (None, None) | (Some(None), Some(None)) => (),
                                (Some(Some(actual)), Some(Some(held))) => {
                                    assert!(std::ptr::eq(actual, held))
                                }
                                _ => panic!("missing key, non-call and call must stay distinct"),
                            }
                        }
                    }
                }
                (
                    calls,
                    plain,
                    absent,
                    MAX_REPLAY_WORK_UNITS - budget.remaining,
                )
            })
        });
    complete(metrics);
    assert!(!failed && first.is_none() && charged > 0);
    let (calls, plain, absent, work) = counts;
    println!("lookup {label} calls={calls} plain={plain} absent={absent} work={work} charged={charged} {metrics:?}");
}

pub(super) fn run() {
    let tails = bare_tails();
    producer_boundaries(&tails);
    check_reads(&tails, "tails");
    check_reads(&alternating::alternating(), "alternating");
}
