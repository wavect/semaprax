//! Generic forwarding from a value binding in a Copy record match.
use super::checked;

const SOURCE: &str = r#"module infer.copy_match;
@id("infer.cell") record Cell<T> { @id("infer.cell.value") value: T, }
@id("infer.identity") fn identity<U>(value: U) -> U { value }
@id("infer.contents") fn contents<T>(cell: Cell<T>) -> T {
    match cell { Cell { value: item } => identity(item), }
}
@id("app.main") fn main() -> i64 {
    let flag = contents<bool>(Cell<bool> { value: true });
    let number = contents<i64>(Cell<i64> { value: 42 });
    if flag { number } else { 0 }
}
"#;

#[test]
fn copy_match_binding_infers_forwarded_type() {
    let inferred = checked(
        &SOURCE
            .replace("contents<bool>(", "contents(")
            .replace("contents<i64>(", "contents("),
    );
    let explicit = checked(&SOURCE.replace("identity(item)", "identity<T>(item)"));
    let instances = |program: &semaprax::hir::ResolvedProgram| {
        program
            .function_instances
            .iter()
            .map(|instance| (instance.id.clone(), instance.type_arguments.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(instances(&inferred), instances(&explicit));
}

#[test]
fn copy_match_does_not_admit_owned_payload() {
    let source = SOURCE.replace(
        "contents<i64>(Cell<i64> { value: 42 })",
        "contents<Bytes>(Cell<Bytes> { value: bytes_zeroed(1usize) })",
    );
    assert_ne!(source, SOURCE);
    let errors = semaprax::check(&source, "owned-copy-match.spx").unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-T225"), "{errors:?}");
}
