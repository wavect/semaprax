use super::*;

const SOURCE: &str = r#"module test.joins;

@id("joined")
fn joined(rounds: i64, zero: i64) -> string
{
    let mut line = "é";
    for i in 0..rounds {
        line = line + "ab" + string_from_i64(12 / (zero - i)) + "cd";
    }
    line
}

@id("read")
fn read() -> string
{
    let mut line = "ab";
    line = line + "-" + string_from_str(string_as_str(line));
    line
}

@id("main")
fn main() -> i64
{
    0
}
"#;

/// The joins in place take the steps of the calls: with every budget, and also
/// when an operand after the first join fails, the outcome is that of a watched
/// evaluation, which keeps the calls.
#[test]
fn joins_in_place_are_the_calls_for_every_budget() {
    let program = hir::resolve(&crate::check(SOURCE, "joins.spx").unwrap()).unwrap();
    let admitted = admitted_resolved_functions(&program);
    let never = std::sync::atomic::AtomicBool::new(false);
    for (id, arguments, text) in [
        ("joined", vec![2, 3], Some("éab4cdab6cd")),
        ("joined", vec![3, 1], None),
        ("read", vec![], Some("ab-ab")),
    ] {
        let function = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == id)
            .unwrap();
        let run = |budget, cancellation| {
            let mut evaluator = Evaluator::new_prepared(
                FunctionLookup::Borrowed(&admitted),
                BTreeMap::new(),
                &program.declarations,
                budget,
                0,
                cancellation,
            );
            let values = function
                .params
                .iter()
                .zip(&arguments)
                .map(|(param, value)| (param.id.clone(), Value::Int(*value)))
                .collect();
            let outcome = evaluator.call_frame(function, values, 0);
            (format!("{outcome:?}"), outcome.ok(), evaluator.steps)
        };
        let (_, value, steps) = run(10_000, PreparedCancellation::Never);
        assert_eq!(value, text.map(|text| Value::String(text.to_owned())));
        for budget in 0..=steps {
            assert_eq!(
                run(budget, PreparedCancellation::Never),
                run(budget, PreparedCancellation::Atomic(&never)),
                "{id} with {budget} steps"
            );
        }
    }
}
