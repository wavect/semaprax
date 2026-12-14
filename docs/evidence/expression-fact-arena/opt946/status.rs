//! Exercise the real status owner through complete ordinary replay.
use super::*;
use crate::cleanup_plan::replay::{expression_facts, validate_status_sources};
use crate::cleanup_plan::StatusProducer;

fn program() -> ResolvedProgram {
    use std::fmt::Write as _;
    let mut source = String::from(
        "module retained.rows; @id(\"rows.add\") fn add(x:i64)->i64 requires x>=0 ensures result>=0 {x+1} @id(\"rows.main\") fn main()->i64 {",
    );
    for n in 0..64 {
        write!(source, "let v{n}=add(0)+3-2*4/2%3;").unwrap();
    }
    source.push_str("-1}");
    crate::hir::resolve(&crate::check(&source, "retained-rows.spx").unwrap()).unwrap()
}

fn refusal(expected: &Diagnostic, run: impl FnOnce() -> Diagnostic) -> (usize, Metrics) {
    let (((), metrics), failed, charged, first) =
        ledger::with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                let actual = run();
                assert_eq!(actual.code, expected.code);
                assert_eq!(actual.severity, expected.severity);
                assert_eq!(actual.message, expected.message);
                assert_eq!(actual.path, expected.path);
                assert_eq!(actual.span, expected.span);
                assert_eq!(actual.help, expected.help);
            })
        });
    assert!(!failed && first.is_none() && charged > 0);
    complete(metrics);
    (charged, metrics)
}

pub(super) fn run() {
    let mut program = program();
    let index = program
        .functions
        .iter()
        .position(|f| f.id.as_str() == "rows.main")
        .unwrap();
    let function = &program.functions[index];
    let sources = &function.cleanup_plan.status_sources;
    let minimum = expression_facts::receiving::SCOPE_MIN_ROWS;
    assert!(sources.len() >= minimum && sources.len() >= 3);
    let calls = sources
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            matches!(s.producer, StatusProducer::PropagatedCall { .. }).then_some(i)
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 64);
    let plain = {
        let facts = expression_facts(function).unwrap();
        validate_status_sources(function, &facts).unwrap();
        facts
            .iter()
            .find(|(key, value)| {
                value.is_none() && sources.iter().all(|s| &s.id.expression != *key)
            })
            .unwrap()
            .0
            .clone()
    };
    println!(
        "status rows={} calls={} minimum={minimum}",
        sources.len(),
        calls.len()
    );
    invocation_boundaries(&program);
    for position in [0, calls.len() / 2, calls.len() - 1] {
        let row = calls[position];
        for case in ["missing", "plain", "wrong", "duplicate"] {
            let sources = &mut program.functions[index].cleanup_plan.status_sources;
            let original = sources[row].clone();
            match case {
                "missing" => {
                    sources[row].id.expression = ExpressionId::from_owned("foreign\0λ".into())
                }
                "plain" => sources[row].id.expression = plain.clone(),
                "wrong" => {
                    let StatusProducer::PropagatedCall { callee } = &mut sources[row].producer
                    else {
                        unreachable!()
                    };
                    *callee = crate::hir::DeclarationId::new("other.callee");
                }
                "duplicate" => sources.insert(row + 1, original.clone()),
                _ => unreachable!(),
            }
            let function = &program.functions[index];
            let facts = expression_facts(function).unwrap();
            let expected = validate_status_sources(function, &facts).unwrap_err();
            // Full replay authenticates the status inventory before lookup.
            let early =
                crate::cleanup_plan::replay::validate_required_status_sources(&program, function)
                    .unwrap_err();
            let (full, full_metrics) =
                refusal(&early, || validate_program_context(&program).unwrap_err());
            // Independently exercise the immediate arena receiver without
            // forging any inventory certificate or prepaying a session.
            let (charged, metrics) = refusal(&expected, || {
                let mut budget = ReplayBudget::new();
                let arena = expression_facts::with_budget(function, &mut budget).unwrap();
                assert!(matches!(&arena, Facts::Arena(_)));
                expression_facts::receiving::validate_status_sources(function, &arena, &mut budget)
                    .unwrap_err()
            });
            println!("status position={position} row={row} case={case} charged={charged} {metrics:?} full={full} {full_metrics:?} expected={expected:?} early={early:?}");
            let sources = &mut program.functions[index].cleanup_plan.status_sources;
            if case == "duplicate" {
                assert_eq!(sources.remove(row + 1), original);
            } else {
                sources[row] = original;
            }
        }
    }
}
