//! Declared-sort and literal-grammar regressions for [`super::parse_model`].
//!
//! Each hostile entry is checked alone and beside valid entries, because one
//! bad definition must reject the whole model rather than yield a partial one.

use super::{parse_model, ModelValue};

const MAX: &str = "170141183460469231731687303715884105727";
const MIN_MAGNITUDE: &str = "170141183460469231731687303715884105728";
const ABOVE_MIN_MAGNITUDE: &str = "170141183460469231731687303715884105729";

fn entry(name: &str, sort: &str, value: &str) -> String {
    format!("(define-fun {name} () {sort} {value})")
}

fn assert_value(sort: &str, value: &str, expected: ModelValue) {
    let text = format!("({})", entry("a", sort, value));
    let model = parse_model(&text).unwrap_or_else(|error| panic!("`{text}` rejected: {error}"));
    assert_eq!(model.len(), 1, "{text}");
    assert_eq!(model.get("a"), Some(&expected), "{text}");
}

fn assert_rejected(sort: &str, value: &str) {
    let hostile = entry("a", sort, value);
    let before = entry("x", "Int", "1");
    let after = entry("y", "Bool", "true");
    for text in [
        format!("({hostile})"),
        format!("({before} {hostile})"),
        format!("({hostile} {after})"),
        format!("({before} {hostile} {after})"),
    ] {
        let result = parse_model(&text);
        assert!(result.is_err(), "`{text}` accepted as {result:?}");
    }
}

#[test]
fn accepts_values_of_the_declared_sort() {
    assert_value("Int", "0", ModelValue::Int(0));
    assert_value("Int", "5", ModelValue::Int(5));
    assert_value("Int", "(- 5)", ModelValue::Int(-5));
    assert_value("Int", "(-\n    5)", ModelValue::Int(-5));
    assert_value("Bool", "true", ModelValue::Bool(true));
    assert_value("Bool", "false", ModelValue::Bool(false));
}

#[test]
fn accepts_semantic_type_extremes() {
    assert_value(
        "Int",
        "9223372036854775807",
        ModelValue::Int(i64::MAX.into()),
    );
    assert_value(
        "Int",
        "(- 9223372036854775808)",
        ModelValue::Int(i64::MIN.into()),
    );
    assert_value(
        "Int",
        "18446744073709551615",
        ModelValue::Int(u64::MAX.into()),
    );
}

#[test]
fn accepts_host_integer_extremes() {
    assert_value("Int", MAX, ModelValue::Int(i128::MAX));
    assert_value("Int", &format!("(- {MAX})"), ModelValue::Int(-i128::MAX));
    // The magnitude of `i128::MIN` is not itself an `i128`, so negating a
    // parsed positive value cannot produce this result.
    assert_value(
        "Int",
        &format!("(- {MIN_MAGNITUDE})"),
        ModelValue::Int(i128::MIN),
    );
}

#[test]
fn rejects_out_of_range_integers_without_panicking() {
    assert_rejected("Int", MIN_MAGNITUDE);
    assert_rejected("Int", &format!("(- {ABOVE_MIN_MAGNITUDE})"));
    // Past `u128::MAX`, so a wider magnitude type cannot hide the overflow.
    let huge = "9".repeat(100);
    assert_rejected("Int", &huge);
    assert_rejected("Int", &format!("(- {huge})"));
}

#[test]
fn rejects_a_literal_of_the_other_sort() {
    assert_rejected("Int", "true");
    assert_rejected("Int", "false");
    assert_rejected("Bool", "0");
    assert_rejected("Bool", "1");
    assert_rejected("Bool", "(- 1)");
}

#[test]
fn rejects_malformed_or_unsupported_sorts() {
    for sort in [
        "Real",
        "String",
        "int",
        "bool",
        "INT",
        "Integer",
        "()",
        "(Int)",
        "(Bool)",
        "(Int Bool)",
        "(_ BitVec 8)",
        "(Array Int Int)",
    ] {
        for value in ["1", "(- 1)", "true"] {
            assert_rejected(sort, value);
        }
    }
}

#[test]
fn rejects_missing_or_extra_sort_and_value_fields() {
    for text in [
        "((define-fun a () 1))",
        "((define-fun a () Int))",
        "((define-fun a Int 1))",
        "((define-fun a () Int Int 1))",
        "((define-fun a () Int 1 2))",
        "((define-fun a () Int - 1))",
    ] {
        let result = parse_model(text);
        assert!(result.is_err(), "`{text}` accepted as {result:?}");
    }
}

#[test]
fn rejects_invalid_negation() {
    for value in [
        "(- (- 5))",
        "(- (- (- 5)))",
        "(-)",
        "(- 5 3)",
        "(- true)",
        "(- x)",
        "(- (5))",
        "(- ())",
        // A signed host integer spelling is not an SMT-LIB numeral.
        "(- -5)",
        "(- +5)",
        "-5",
        "+5",
        "-0",
        "-",
    ] {
        assert_rejected("Int", value);
    }
    // The host integer parser accepts this spelling, and negating its value
    // overflows.
    assert_rejected("Int", &format!("-{MIN_MAGNITUDE}"));
    assert_rejected("Int", &format!("(- -{MIN_MAGNITUDE})"));
}

#[test]
fn rejects_nonliteral_integer_values() {
    for value in [
        "(+ 1 2)",
        "(+ 1)",
        "(* 2 3)",
        "(ite true 1 2)",
        "(5)",
        "()",
        "x",
        "1.0",
        "(/ 1 2)",
        "1e3",
        "0x10",
        "#x10",
        "#b1",
        "1_000",
        "\u{0665}",
    ] {
        assert_rejected("Int", value);
    }
}

#[test]
fn rejects_nonliteral_boolean_values() {
    for value in [
        "(not true)",
        "(- true)",
        "(and true false)",
        "(= 1 1)",
        "(true)",
        "()",
        "True",
        "FALSE",
        "x",
    ] {
        assert_rejected("Bool", value);
    }
}

#[test]
fn rejects_ambiguous_names_before_remapping() {
    let ordinary = entry("x", "Int", "1");
    for name in ["|x|", "1", "x;", "x|", "x\0", "\"x\""] {
        let other = entry(name, "Bool", "true");
        for text in [format!("({other})"), format!("({ordinary} {other})")] {
            assert!(parse_model(&text).is_err(), "{text:?}");
        }
    }
}

#[test]
fn rejects_duplicate_definitions() {
    let pairs = [
        (("Int", "1"), ("Int", "2")),
        // Agreement does not make a repeated definition legal.
        (("Int", "1"), ("Int", "1")),
        (("Bool", "true"), ("Bool", "true")),
        (("Int", "1"), ("Bool", "true")),
        (("Bool", "false"), ("Int", "0")),
    ];
    for ((first_sort, first_value), (second_sort, second_value)) in pairs {
        let first = entry("a", first_sort, first_value);
        let between = entry("b", "Int", "3");
        let second = entry("a", second_sort, second_value);
        for text in [
            format!("({first} {second})"),
            format!("({first} {between} {second})"),
        ] {
            let result = parse_model(&text);
            assert!(result.is_err(), "`{text}` accepted as {result:?}");
        }
    }
}

#[test]
fn keeps_every_value_of_a_mixed_valid_model() {
    let text = format!(
        "(\n  {}\n  {}\n  {}\n  {}\n)",
        entry("low", "Int", &format!("(- {MIN_MAGNITUDE})")),
        entry("ok", "Bool", "false"),
        entry("high", "Int", MAX),
        entry("yes", "Bool", "true"),
    );
    let model = parse_model(&text).expect("valid mixed model");
    assert_eq!(model.len(), 4);
    assert_eq!(model.get("low"), Some(&ModelValue::Int(i128::MIN)));
    assert_eq!(model.get("ok"), Some(&ModelValue::Bool(false)));
    assert_eq!(model.get("high"), Some(&ModelValue::Int(i128::MAX)));
    assert_eq!(model.get("yes"), Some(&ModelValue::Bool(true)));
}
