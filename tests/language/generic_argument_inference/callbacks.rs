use super::checked;

const PROVIDER: &str =
    include_str!("../../../benchmarks/cross-language-v1/ailang/pipeline/provider.spx");
const HELPERS: &str = r#"
@id("test.inc") fn increment(x: i64) -> i64 { x + 1 }
@id("test.even") fn even(x: i64) -> bool { x % 2 == 0 }
@id("test.add") fn add(a: i64, b: i64) -> i64 { a + b }
@id("test.wrong") fn wrong(x: bool) -> bool { x }
"#;

fn source(call: &str) -> String {
    PROVIDER
        .replace("@id(\"acme.pipeline.main\")", HELPERS)
        .replace(
            "fn main() -> i64\n{\n    0\n}",
            &format!(
                r#"
@id("acme.pipeline.main") fn main() -> i64 {{
    let values = vec_push<i64>(vec_with_capacity<i64>(1usize), 1);
    {call}
}}
"#
            ),
        )
}

#[test]
fn omitted_nested_callback_adapters_match_explicit_instances() {
    let implicit = source("fold(filter(map(values, increment), even), 0, add)");
    let explicit = source("fold<i64>(filter<i64>(map<i64>(values, increment), even), 0, add)");
    assert_ne!(implicit, explicit);
    let inferred = checked(&implicit);
    let explicit = checked(&explicit);
    assert_eq!(inferred.function_instances, explicit.function_instances);
    let main = inferred
        .functions
        .iter()
        .find(|f| f.id.as_str() == "acme.pipeline.main")
        .unwrap();
    let mut calls = Vec::new();
    semaprax::hir::function_value::walk(main, |expr| {
        if let semaprax::hir::ResolvedExprKind::Call {
            callee,
            instance: Some(id),
            ..
        } = &expr.kind
        {
            let target = inferred
                .function_instances
                .iter()
                .find(|i| &i.id == id)
                .unwrap();
            assert_eq!(callee, &target.template);
            calls.push(callee.as_str());
        }
    });
    calls.sort_unstable();
    assert_eq!(calls, ["gc.filter", "gc.fold", "gc.map"]);
    assert_eq!(inferred.functions.len(), explicit.functions.len());
}

#[test]
fn callback_evidence_refuses_conflicts_and_shadowing() {
    for call in [
        "fold(filter(map(values, wrong), even), 0, add)",
        "let increment = 1; fold(filter(map(values, increment), even), 0, add)",
        "fold(filter(map(values, increment), even), 0, even)",
    ] {
        let errors = semaprax::check(&source(call), "callback-inference.spx").unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == "SPX-T225"),
            "{call}: {errors:?}"
        );
    }
}
