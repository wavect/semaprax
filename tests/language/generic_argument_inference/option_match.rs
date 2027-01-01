//! Generic option match bindings retain the caller's type argument.
use super::*;

const SOURCE: &str = r#"module infer.option_match;
@id("infer.identity") fn identity<U>(value: U) -> U { value }
@id("infer.choose") fn choose<T>(x: Option<T>, fallback: T) -> T {
    match x {
        Option::Some { value: item } => identity(item),
        Option::None {} => fallback,
    }
}
@id("infer.main") fn main() -> i64 {
    let one = choose(Option<i64>::Some { value: 40 }, 0);
    let two = choose(Option<i64>::None {}, 2);
    let yes = choose(Option<bool>::Some { value: true }, false);
    let fallback = choose(Option<bool>::None {}, true);
    if yes && fallback { one + two } else { 0 }
}
"#;

#[test]
fn generic_option_match_infers_symbolic_and_concrete_arguments() {
    let inferred = checked(SOURCE);
    let explicit_source = SOURCE
        .replace("identity(item)", "identity<T>(item)")
        .replace("choose(Option<i64>", "choose<i64>(Option<i64>")
        .replace("choose(Option<bool>", "choose<bool>(Option<bool>");
    let explicit = checked(&explicit_source);
    let instances = |program: &semaprax::hir::ResolvedProgram| {
        program
            .function_instances
            .iter()
            .map(|instance| (instance.id.clone(), instance.type_arguments.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(instances(&inferred), instances(&explicit));
    let directory = crate::temp_dir::TempDir::new("generic-option-match");
    let path = directory.join("main.spx");
    for source in [SOURCE, explicit_source.as_str()] {
        std::fs::write(&path, source).unwrap();
        let result = semaprax::interpreter::interpret(
            &path,
            "infer.main",
            &[],
            &semaprax::interpreter::InterpreterOptions::default(),
        )
        .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        assert!(result.returned, "{}", result.envelope);
        assert_eq!(envelope["payload"]["outcome"]["value"], "42");
    }
}

#[test]
fn generic_option_match_rejects_missing_arm_and_owned_payload() {
    let missing = SOURCE.replace("        Option::None {} => fallback,\n", "");
    assert_ne!(missing, SOURCE);
    let errors = semaprax::check(&missing, "missing-option-arm.spx").unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-M101"), "{errors:?}");
    let owned = SOURCE.replace(
        "fn choose<T>(x: Option<T>, fallback: T)",
        "fn choose<T>(x: own Option<T>, fallback: T)",
    );
    assert_ne!(owned, SOURCE);
    let errors = semaprax::check(&owned, "owned-option-match.spx").unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-O002"), "{errors:?}");
}
