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

#[test]
fn callback_vec_literals_and_nested_inference_match_explicit_vectors() {
    let inferred_source = source(
        "let first = map(vec_of<i64>(0, 1, 2), increment); \
         let again = filter(map(vec_of<i64>(2, 2, 0), increment), even); \
         let empty = map(vec_with_capacity<i64>(0usize), increment); \
         i64_from_usize(vec_len<i64>(first)) + i64_from_usize(vec_len<i64>(again)) + i64_from_usize(vec_len<i64>(empty))",
    );
    let explicit_source = inferred_source
        .replace("map(vec_of", "map<i64>(vec_of")
        .replace("map(vec_with_capacity", "map<i64>(vec_with_capacity")
        .replace("filter(map<i64>", "filter<i64>(map<i64>");
    assert_ne!(inferred_source, explicit_source);
    let inferred = checked(&inferred_source);
    let explicit = checked(&explicit_source);
    assert_eq!(inferred.function_instances, explicit.function_instances);
    let directory = crate::temp_dir::TempDir::new("inferred-callback-literals");
    let path = directory.join("main.spx");
    for input in [&inferred_source, &explicit_source] {
        std::fs::write(&path, input).unwrap();
        let result = semaprax::interpreter::interpret(
            &path,
            "acme.pipeline.main",
            &[],
            &semaprax::interpreter::InterpreterOptions::default(),
        )
        .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        assert!(result.returned, "{}", result.envelope);
        assert_eq!(envelope["payload"]["outcome"]["value"], "3");
    }
}

#[test]
fn callback_inference_observes_shadowing_and_rejects_bad_signatures() {
    let shadowed = source(
        "let increment = alternate; let output = map(vec_of<i64>(0, 1, 2), increment); i64_from_usize(vec_len<i64>(output))",
    ).replace(HELPERS, &format!("{HELPERS}\n@id(\"test.alternate\") fn alternate(x:i64)->i64 {{ x }}"));
    checked(&shadowed);
    for call in [
        "let output = map(vec_of<i64>(true), increment); i64_from_usize(vec_len<i64>(output))",
        "let output = map<bool>(vec_of<i64>(0, 1, 2), increment); i64_from_usize(vec_len<i64>(output))",
        "let output = map(vec_of<i64>(0, 1, 2), wrong); i64_from_usize(vec_len<i64>(output))",
        "let increment = 1; let output = map(vec_of<i64>(0, 1, 2), increment); i64_from_usize(vec_len<i64>(output))",
    ] {
        let errors = semaprax::check(&source(call), "bad-callback-literal.spx").unwrap_err();
        assert!(!errors.is_empty(), "{call}");
    }
}

fn mixed_pipeline(body: &str) -> String {
    format!(
        r#"{}
{HELPERS}
@id("test.count") fn count(total:i64, yes:bool)->i64 {{ if yes {{total + 1}} else {{total}} }}
@id("test.main") fn main()->i64 {{ {body} }}
"#,
        include_str!("../../../std/list/src/list.spx")
    )
}

#[test]
fn mixed_callbacks_infer_both_vectors_from_a_push() {
    let body = "fold_into(map_to(vec_push<i64>(vec_with_capacity<i64>(1usize),8),even),0,count)";
    let explicit = body
        .replace("map_to(", "map_to<i64,bool>(")
        .replace("fold_into(", "fold_into<bool,i64>(");
    let inferred = checked(&mixed_pipeline(body));
    let explicit = checked(&mixed_pipeline(&explicit));
    assert_eq!(inferred.function_instances, explicit.function_instances);
    for bad in [
        body.replace(",8)", ",true)"),
        body.replace(",8)", ")"),
        body.replace(",even)", ",wrong)"),
        body.replace(",count)", ",even)"),
        "let v = vec_with_capacity<i64>(1usize); let x = map_to(vec_push<i64>(v,8), even); i64_from_usize(vec_len<i64>(v))".to_owned(),
    ] {
        let errors = semaprax::check(&mixed_pipeline(&bad), "bad-push.spx").unwrap_err();
        assert!(!errors.is_empty(), "{bad}");
    }
}

#[test]
fn mixed_callbacks_show_every_type_parameter_in_declaration_order() {
    for call in [
        "map_to(range(0,2), wrong)",
        "map_to<i64>(range(0,2), even)",
        "map_to<i64,bool,u8>(range(0,2), even)",
    ] {
        let body = format!("let out = {call}; i64_from_usize(vec_len<bool>(out))");
        let errors = semaprax::check(&mixed_pipeline(&body), "bad-arity.spx").unwrap_err();
        let hint = errors
            .iter()
            .find(|e| e.code == "SPX-T225")
            .and_then(|e| e.help.as_deref())
            .unwrap_or_else(|| panic!("{call}: {errors:?}"));
        assert!(hint.contains("map_to<T, U>(…)"), "{hint}");
        assert!(!hint.contains("map_to<i64>(…)"), "{hint}");
        assert_eq!(hint.contains("inference"), !call.contains('<'));
    }
}
