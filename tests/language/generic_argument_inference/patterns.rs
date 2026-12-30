//! Omitted generic vectors inferred from bindings introduced by patterns.
use super::*;

const SOURCE: &str = r#"module infer.patterns;
@id("infer.cell") record Cell<T> { @id("infer.cell.value") value: T, }
@id("infer.identity") fn identity<T>(value: T) -> T { value }
@id("infer.same") fn same<T>(left: T, right: T) -> T { left }
@id("infer.option") fn option(value: Option<i64>) -> i64 {
    match value {
        Option::Some { value: item } => identity(item),
        Option::None {} => 0,
    }
}
@id("infer.record") fn record_value(cell: Cell<bool>) -> bool {
    match cell { Cell { value: enabled } => identity(enabled), }
}
@id("infer.number") fn record_number(cell: Cell<i64>) -> i64 {
    match cell { Cell { value: item } => identity(item), }
}
@id("infer.nested") fn nested(value: Option<i64>, flag: Option<bool>) -> i64 {
    match value {
        Option::Some { value: item } => match flag {
            Option::Some { value: enabled } => if identity(enabled) { same(item, identity(item)) } else { 0 },
            Option::None {} => 0,
        },
        Option::None {} => 0,
    }
}
@id("infer.shadow") fn shadow(outer: bool, value: Option<i64>) -> i64 {
    let before = identity(outer);
    match value {
        Option::Some { value: item } => if before { identity(item) } else { 0 },
        Option::None {} => 0,
    }
}
@id("infer.main") fn main() -> i64 {
    let number = record_number(Cell<i64> { value: 41 });
    let item = option(Option<i64>::Some { value: number });
    let flag = record_value(Cell<bool> { value: true });
    nested(Option<i64>::Some { value: item }, Option<bool>::Some { value: flag }) + shadow(false, Option<i64>::None {})
}
"#;

#[test]
fn match_pattern_bindings_infer_generic_argument_vectors() {
    let inferred = checked(SOURCE);
    let explicit = checked(&explicit_calls());
    assert_eq!(inferred.function_instances, explicit.function_instances);
    assert_eq!(inferred.functions.len(), explicit.functions.len());
}

#[test]
fn match_pattern_bindings_reject_conflicts_and_do_not_escape_arms() {
    let shadow = SOURCE
        .replace("fn shadow(outer: bool", "fn shadow(item: bool")
        .replace("identity(outer)", "identity(item)");
    let errors = semaprax::check(&shadow, "pattern-shadow.spx").unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-M104"),
        "{errors:?}"
    );
    let bad = SOURCE.replace("same(item, identity(item))", "same(item, true)");
    assert_ne!(bad, SOURCE);
    let errors = semaprax::check(&bad, "bad-pattern-inference.spx").unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-T225"),
        "{errors:?}"
    );
    let leak = SOURCE.replace(
        "Option::None {} => 0,\n    }\n}\n@id(\"infer.record\")",
        "Option::None {} => identity(item),\n    }\n}\n@id(\"infer.record\")",
    );
    assert_ne!(leak, SOURCE);
    let errors = semaprax::check(&leak, "pattern-scope.spx").unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-T202"),
        "{errors:?}"
    );
}

#[test]
fn nested_owned_markers_forward_the_callers_parameter() {
    let source = r#"
module test.generic_composition;
@id("c.pair") record Pair<A,B> { @id("c.payload") payload:A, @id("c.marker") marker:B, }
@id("c.wrap") record Wrap<A> { @id("c.value") value:A, }
@id("c.id") fn identity<U>(v:U)->U {v}
@id("c.rebuild") fn rebuild<T>(value:own Wrap<Pair<Bytes,T>>)->Wrap<Pair<Bytes,T>> {
    match own value {
        Wrap { value: Pair { payload, marker: tag } } => Wrap<Pair<Bytes,T>> {
            value: Pair<Bytes,T> { payload:payload, marker:identity(tag) }
        },
    }
}
@id("c.flag") fn flag(value:own Wrap<Pair<Bytes,bool>>)->Wrap<Pair<Bytes,bool>> {rebuild<bool>(value)}
@id("c.number") fn number(value:own Wrap<Pair<Bytes,i64>>)->Wrap<Pair<Bytes,i64>> {rebuild<i64>(value)}
@id("app.main") fn main()->i64 {0}
"#;
    let inferred = checked(source);
    let explicit = checked(&source.replace("identity(tag)", "identity<T>(tag)"));
    assert_eq!(inferred.function_instances.len(), 4);
    for (a, b) in inferred
        .function_instances
        .iter()
        .zip(&explicit.function_instances)
    {
        assert_eq!(a.id, b.id);
        assert_eq!(a.type_arguments, b.type_arguments);
    }
}

fn explicit_calls() -> String {
    SOURCE
        .replace("identity(item)", "identity<i64>(item)")
        .replace("identity(enabled)", "identity<bool>(enabled)")
        .replace("identity(outer)", "identity<bool>(outer)")
        .replace(
            "same(item, identity<i64>(item))",
            "same<i64>(item, identity<i64>(item))",
        )
}

#[test]
fn inferred_match_calls_execute_for_both_concrete_payload_types() {
    let directory = crate::temp_dir::TempDir::new("generic-pattern-execute");
    let path = directory.join("main.spx");
    for text in [SOURCE, &explicit_calls()] {
        std::fs::write(&path, text).unwrap();
        let result = semaprax::interpreter::interpret(
            &path,
            "infer.main",
            &[],
            &semaprax::interpreter::InterpreterOptions::default(),
        )
        .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        assert!(result.returned, "{}", result.envelope);
        assert_eq!(envelope["payload"]["outcome"]["value"], "41");
    }
}
