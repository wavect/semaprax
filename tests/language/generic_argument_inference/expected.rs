use super::checked;

const PREFIX: &str = r#"
module std.collections;
@id("std.collections.vec.with-capacity")
fn with_capacity<T>(capacity: usize) -> Vec<T> { vec_with_capacity<T>(capacity) }
"#;

#[test]
fn expected_vec_type_matches_explicit_wrapper_instances() {
    let source = format!(
        r#"{PREFIX}
@id("test.make-bools")
fn make_bools() -> Vec<bool> {{ with_capacity(2usize) }}
@id("app.main")
fn main() -> i64 {{
    let mut values: Vec<i64> = with_capacity(2usize);
    values = vec_push<i64>(values, 7);
    let flags = make_bools();
    if vec_len<i64>(values) == 1usize && vec_len<bool>(flags) == 0usize {{ 0 }} else {{ 1 }}
}}
"#
    );
    let explicit = source
        .replace(
            "-> Vec<bool> { with_capacity(2usize) }",
            "-> Vec<bool> { with_capacity<bool>(2usize) }",
        )
        .replace(
            "values: Vec<i64> = with_capacity(2usize)",
            "values: Vec<i64> = with_capacity<i64>(2usize)",
        );
    assert_ne!(source, explicit);
    let inferred = checked(&source);
    let explicit = checked(&explicit);
    assert_eq!(inferred.function_instances, explicit.function_instances);
    assert_eq!(inferred.functions.len(), explicit.functions.len());
}

#[test]
fn expected_type_does_not_guess_missing_or_incompatible_slots() {
    for body in [
        "let values = with_capacity(2usize); 0",
        "let value: i64 = with_capacity(2usize); value",
    ] {
        let source = format!("{PREFIX} @id(\"app.main\") fn main() -> i64 {{ {body} }}");
        let errors = semaprax::check(&source, "expected-refusal.spx").unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == "SPX-T225"),
            "{errors:?}"
        );
    }
    let source = r#"
module test.missing_slot;
@id("test.choose") fn choose<T, U>(value: T) -> T { value }
@id("app.main") fn main() -> i64 { let chosen: i64 = choose(1); chosen }
"#;
    let errors = semaprax::check(source, "missing-slot.spx").unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-T225"),
        "{errors:?}"
    );
}

#[test]
fn empty_argument_lists_remain_distinct_at_each_initializer() {
    let source = r#"module test.expected;
@id("empty") fn empty<T>() -> Vec<T> { vec_with_capacity<T>(0usize) }
@id("app.main") fn main() -> i64 {
    let a: Vec<i64> = empty();
    let b: Vec<bool> = empty();
    if vec_len<i64>(a) == 0usize && vec_len<bool>(b) == 0usize { 0 } else { 1 }
}
"#;
    let inferred = checked(source);
    let explicit = checked(
        &source
            .replace("Vec<i64> = empty()", "Vec<i64> = empty<i64>()")
            .replace("Vec<bool> = empty()", "Vec<bool> = empty<bool>()"),
    );
    assert_eq!(inferred.function_instances.len(), 2);
    assert_eq!(inferred.function_instances, explicit.function_instances);
}
