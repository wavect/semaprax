//! #3229: a vector index and the value read there can count in different types.
use semaprax::ast::{quantifiers, Type};
use semaprax::{check, formatted, graph};

fn source(element: &str, index: &str, clause: &str) -> String {
    format!(
        r#"module bounds;
@id("bounds.pick") fn pick(v: borrow Vec<{element}>, k: {index}) -> i64
    requires {clause}
{{ 7 }}
@id("bounds.main") fn main() -> i64 {{ 0 }}
"#
    )
}

fn round_trip(source: &str, expected: Type) {
    let path = "bounds.spx";
    let project = |text: &str| {
        let program = check(text, path).unwrap_or_else(|errors| panic!("{text}\n{errors:?}"));
        let each = program
            .functions
            .iter()
            .find(|f| quantifiers::is_check(f) && f.params[0].name == "j")
            .unwrap();
        assert_eq!(each.params[0].ty, expected, "{text}");
        graph::to_json(&program).unwrap()
    };
    let original = project(source);
    let printed = formatted(source, path).unwrap();
    assert!(printed.contains("exists j"), "{printed}");
    assert!(!printed.contains("exists_"), "{printed}");
    assert_eq!(formatted(&printed, path).unwrap(), printed);
    assert_eq!(project(&printed), original);
}

#[test]
fn the_element_type_decides_direct_and_canonical_quantifier_bounds() {
    for (element, index, ty) in [("i64", "usize", Type::I64), ("usize", "i64", Type::Usize)] {
        for bound in ["v[k]".to_owned(), format!("vec_get<{element}>(v, k)")] {
            for clause in [
                format!("exists j in 0..{bound}: j == 0"),
                format!("exists j in ({bound})..4: j < 4"),
                format!("exists j: {element} in 0..{bound}: j == 0"),
            ] {
                round_trip(&source(element, index, &clause), ty.clone());
            }
        }
    }
}

#[test]
fn outer_list_elements_and_cast_indices_keep_their_own_bound_types() {
    let clause = "forall x in v: (exists j in 0..x: j == 0)";
    for (element, ty) in [("i64", Type::I64), ("usize", Type::Usize)] {
        round_trip(&source(element, "usize", clause), ty);
    }
    // An ordinary parameter used only after the nested range separator
    // must also be captured. An inner binder only shadows a list element
    // in the predicate, leaving its own upper bound in the outer scope.
    let parameter = "forall i in 0..1: (exists j in 0..k: j == 0)";
    round_trip(&source("i64", "usize", parameter), Type::Usize);
    let shadowed = "forall j in v: (exists j in 0..j: j == 0)";
    round_trip(&source("i64", "usize", shadowed), Type::I64);
    for clause in [
        "exists j in 0..v[k as usize]: j == 0",
        "exists j in 0..=v[k as usize]: j == 0",
    ] {
        round_trip(&source("i64", "i64", clause), Type::I64);
    }
}

#[test]
fn local_vector_bounds_use_the_element_unless_the_read_itself_is_cast() {
    let source = r#"module bounds;
@id("bounds.main") fn main() -> i64 {
    let v: Vec<i64> = [2, 3];
    let k: usize = 1usize;
    let found = exists j in 0..v[k]: j == 2;
    if found { 7 } else { 0 }
}
"#;
    round_trip(source, Type::I64);
    round_trip(&source.replace("v[k]", "v[k] as usize"), Type::Usize);
    super::default_prints(source, 7, "");
}

#[test]
fn conflicting_quantifier_bound_types_still_refuse_the_argument() {
    for clause in [
        "exists j: usize in 0..v[k]: j == 0",
        "exists j in 0usize..vec_get<i64>(v, k): j == 0",
    ] {
        let errors = check(&source("i64", "usize", clause), "bounds.spx").unwrap_err();
        assert!(
            errors
                .iter()
                .any(|d| d.code == "SPX-T205" && d.message.contains("expects usize, received i64")),
            "{clause}: {errors:?}"
        );
    }
}

// #3239: only the operation is necessarily a length.
#[test]
fn length_named_quantifier_parameters_keep_their_declared_integer_type() {
    for name in ["len", "vec_len"] {
        let clause = format!("exists j in 0..{name}: j == 0");
        for (index, ty) in [("i64", Type::I64), ("usize", Type::Usize)] {
            let text = source("i64", index, &clause).replace("k: ", &format!("{name}: "));
            round_trip(&text, ty);
        }
        let conflict = clause.replace("exists j", "exists j: usize");
        let text = source("i64", "i64", &conflict).replace("k: ", &format!("{name}: "));
        let errors = check(&text, "bounds.spx").unwrap_err();
        assert!(
            errors
                .iter()
                .any(|d| d.code == "SPX-T205" && d.message.contains("expects usize, received i64")),
            "{text}: {errors:?}"
        );
    }
    for bound in ["v.len()", "vec_len<i64>(v)"] {
        let clause = format!("exists j in 0..{bound}: j == 0");
        round_trip(&source("i64", "i64", &clause), Type::Usize);
    }
}

#[test]
fn length_named_quantifier_locals_count_over_a_signed_range() {
    let text = r#"module bounds;
@id("bounds.main") fn main() -> i64 {
    let len: i64 = -2;
    let vec_len: i64 = 1;
    let found = exists j in len..vec_len: j == -1;
    if found { 7 } else { 0 }
}
"#;
    round_trip(text, Type::I64);
    super::default_prints(text, 7, "");
}
