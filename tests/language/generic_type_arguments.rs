//! The type arguments of a generic function that passes values of `T` on:
//! every scalar, `string`, and records and variants of plain data (#3000).
use super::owned_text_loop_exits::{
    assert_core_wasm, assert_interpreter, assert_native_settlement, assert_roundtrip, program,
};
use super::payload_free_variants::run_wasm;
use semaprax::hir::{self, OwnershipMode, ResolvedStatement, ResolvedType};

/// Scalars and plain data, for every lane.
const PLAIN: &str = r#"module test.generic_arguments;

@id("point") record Point { @id("point.x") x: i64, @id("point.y") y: i64, }
@id("light") variant Light { @id("light.red") Red, @id("light.green") Green, }

@id("arg.same") fn same<T>(x: T) -> T { x }
@id("arg.pick") fn pick<T>(first: bool, x: T, y: T) -> T { if first { x } else { y } }
@id("arg.equal") fn equal<T>(x: T, y: T) -> bool { x == y }
@id("arg.left") fn left<T, U>(x: T, y: U) -> T { same(x) }
@id("arg.last") fn last<T>(x: T, y: T, n: i64) -> T
{
    let mut kept = x;
    for i in 0..n { if i == 1 { kept = y; } }
    kept
}

@id("run.scalars") fn run_scalars() -> i64
{
    let mut good = 0;
    if same<i64>(4) == 4 { good += 1; }
    if same<i32>(4i32) == 4i32 { good += 1; }
    if same(4u8) == 4u8 { good += 1; }
    if pick(false, 4usize, 5usize) == 5usize { good += 1; }
    if last('a', 'b', 2) == 'b' { good += 1; }
    if equal(1.5f32, 1.5f32) { good += 1; }
    if left(1.5, 'c') == 1.5 { good += 1; }
    if left<bool, u8>(true, 1u8) { good += 1; }
    good
}
@id("run.point") fn run_point() -> i64
{
    let a = Point { x: 1, y: 2 };
    let b = last<Point>(a, Point { x: 30, y: 40 }, 2);
    let c = left<Point, char>(pick(true, a, b), 'z');
    b.x + b.y + c.x + a.y
}
@id("run.light") fn run_light() -> i64
{
    match pick<Light>(false, Light::Red {}, Light::Green {}) { Light::Red {} => 1, Light::Green {} => 2, }
}
"#;

const PLAIN_MAIN: &str = r#"
@id("app.main") fn main() -> i64 { (run_scalars() * 100 + run_point()) * 10 + run_light() }
"#;

/// `string` is owned: each value has one owner on every path.
const TEXTS: &str = r#"
@id("arg.risky") fn risky<T>(x: T, n: i64) -> T
{
    let kept = same<T>(x);
    let share = 12 / (n - 2);
    if share == 4 { return kept; }
    kept
}
@id("arg.checked") fn checked<T>(x: T, y: T) -> T
    requires x == y
    ensures result == result
{ y }
@id("arg.chosen") fn chosen<T>(x: T, y: T, n: i64) -> T
{
    let mut kept = x;
    if n > 2 { kept = y; }
    kept
}
@id("arg.drop") fn drop_it<T>(x: T, n: i64) -> i64 { n }

@id("run.texts") fn run_texts() -> i64
{
    let joined = string_concat(same("ab"), pick<string>(false, "x", "cde"));
    let kept = chosen<string>("no", joined, 3);
    let first = left<string, i64>(kept, 1);
    if equal<string>("same", "same") && !equal("a", "b") { string_len(first) * 10 + drop_it<string>("gone", 4) } else { 0 }
}
@id("run.mixed") fn run_mixed() -> i64
{
    let word = checked<string>("four", "four");
    let spot = left<Point, string>(Point { x: 5, y: 6 }, word);
    string_len(risky<string>("seven..", 5)) + spot.x
}
@id("run.vector") fn run_vector() -> i64 { let v: Vec<i64> = [1, 2]; same(1) + vec_len<i64>(v) as i64 }
@id("run.text-failure") fn run_text_failure() -> i64 { string_len(risky<string>("gone", 2)) }
@id("run.contract-failure") fn run_contract_failure() -> i64 { string_len(checked<string>("a", "b")) }
"#;

fn source() -> String {
    [PLAIN, TEXTS, PLAIN_MAIN].concat()
}

const CASES: &[(&str, &str, bool)] = &[
    ("run.scalars", "ok|8", false),
    ("run.point", "ok|73", false),
    ("run.light", "ok|2", false),
    ("run.texts", "ok|54", true),
    ("run.mixed", "ok|12", false),
    ("run.vector", "ok|3", false),
    ("run.text-failure", "semaprax.arithmetic.v1|4", true),
    ("run.contract-failure", "semaprax.contract.v1|1", true),
];

#[test]
fn generic_type_arguments_roundtrip() {
    assert_roundtrip(&source());
}

#[test]
fn generic_type_arguments_interpreter() {
    assert_interpreter(&source(), CASES);
}

#[test]
fn generic_type_arguments_native_settlement() {
    assert_native_settlement(&source(), CASES);
}

#[test]
fn generic_type_arguments_core_wasm_text_profile() {
    assert_core_wasm(&source(), CASES);
}

#[test]
fn generic_type_arguments_core_wasm() {
    if let Some(result) = run_wasm(&[PLAIN, PLAIN_MAIN].concat(), "generic-type-arguments") {
        assert_eq!(result.trim().trim_end_matches('n'), "8732");
    }
}

/// An instance for `string` is the function written for `string`: the same
/// owners and as many cleanup steps.
#[test]
fn an_instance_for_text_owns_what_the_concrete_function_owns() {
    let body = "{ let kept = if x == y { x } else { y }; let next = kept; next }";
    let resolve = |parameters: &str, ty: &str, call: &str| {
        let source = format!("module test.same_shape;\n@id(\"f\") fn f{parameters}(x: {ty}, y: {ty}) -> {ty} {body}\n@id(\"main\") fn main() -> i64 {{ string_len({call}(\"a\", \"b\")) }}\n");
        hir::resolve(&program(&source)).unwrap()
    };
    let concrete = resolve("", "string", "f");
    let generic = resolve("<T>", "T", "f<string>");
    let written = concrete
        .functions
        .iter()
        .find(|function| function.id.as_str() == "f")
        .unwrap();
    let instance = &generic.function_instances[0].function;
    let owners = |function: &hir::ResolvedFunction| {
        function
            .params
            .iter()
            .map(|parameter| (parameter.ty.clone(), parameter.ownership))
            .collect::<Vec<_>>()
    };
    assert_eq!(owners(instance), owners(written));
    assert_eq!(owners(instance)[0].1, OwnershipMode::Own);
    let plan = |function: &hir::ResolvedFunction| {
        (
            function.cleanup_plan.blocks.len(),
            function.cleanup_plan.edges.len(),
        )
    };
    assert_eq!(plan(instance), plan(written));
}

fn errors(declarations: &str, main: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    let source = format!("module test.refused;\n@id(\"same\") fn same<T>(x: T) -> T {{ x }}\n{declarations}\n@id(\"main\") fn main() -> i64 {{ {main} }}\n");
    semaprax::check(&source, "refused.spx").unwrap_err()
}

/// A body that uses its value twice is valid for scalars. The call for `string`
/// makes it an error at the second use, and the help names the call.
#[test]
fn a_body_that_cannot_own_a_text_is_refused_at_the_place() {
    let twice = "@id(\"twice\") fn twice<T>(x: T) -> T { let y = x; if y == x { x } else { y } }\n@id(\"outer\") fn outer<U>(x: U) -> U { twice(x) }";
    let source = |main: &str| {
        format!("module test.refused;\n{twice}\n@id(\"main\") fn main() -> i64 {{ {main} }}\n")
    };
    semaprax::check(&source("twice<i64>(1) + outer(2)"), "ok.spx").unwrap();
    for call in [
        "string_len(twice(\"a\"))",
        "string_len(outer<string>(\"a\"))",
    ] {
        let refused = semaprax::check(&source(call), "refused.spx").unwrap_err();
        assert_eq!(refused[0].code, "SPX-O101", "{refused:?}");
        let span = refused[0].span.unwrap();
        assert_eq!(&source(call)[span.start..span.end], "x");
        let help = refused[0].help.as_deref().unwrap();
        assert!(help.contains("a call uses `twice<string>`"), "{help}");
    }
    // A record without `: Eq` has no `==`.
    let refused = errors(
        "@id(\"p\") record P { @id(\"p.x\") x: i64, }\n@id(\"eq\") fn eq<T>(x: T, y: T) -> bool { x == y }",
        "if eq<P>(P { x: 1 }, P { x: 1 }) { 1 } else { 0 }",
    );
    assert_eq!(refused[0].code, "SPX-T207", "{refused:?}");
    assert!(refused[0].help.as_deref().unwrap().contains("`eq<P>`"));
}

#[test]
fn owners_other_than_text_are_no_type_arguments() {
    for (declarations, main) in [
        ("@id(\"n\") record N { @id(\"n.s\") s: string, }", "string_len(same<N>(N { s: \"a\" }).s)"),
        ("@id(\"r\") resource R { @id(\"r.drop\") drop trivial; }", "same<R>(1)"),
        ("", "{ let v: Vec<i64> = [1]; vec_len<i64>(same<Vec<i64>>(v)) as i64 }"),
        ("", "{ let o = Option<i64>::Some { value: 1 }; let p = same<Option<i64>>(o); 1 }"),
        ("", "{ let s = \"a\"; let v = string_as_str(s); let w = same<str>(v); 1 }"),
        ("@id(\"g\") fn g<T>(x: T, y: T) -> i64 { let v = vec_of<T>(x, y); vec_len<T>(v) as i64 }", "g<string>(\"a\", \"b\")"),
    ] {
        let refused = errors(declarations, main);
        assert!(refused.iter().any(|error| error.code == "SPX-T225"), "{main}: {refused:?}");
    }
}

#[test]
fn a_forged_instance_for_text_is_refused() {
    let source = "module test.forged;\n@id(\"n\") record N { @id(\"n.s\") s: string, }\n@id(\"p\") record P { @id(\"p.x\") x: i64, }\n@id(\"f\") fn f<T>(x: T) -> T { let kept = x; kept }\n@id(\"main\") fn main() -> i64 { let p = f<P>(P { x: 1 }); string_len(f<string>(\"a\")) + p.x }\n";
    let resolved = hir::resolve(&program(source)).unwrap();
    hir::validate(&resolved).unwrap();
    let text = resolved
        .function_instances
        .iter()
        .position(|instance| instance.type_arguments == [ResolvedType::String])
        .unwrap();
    let refused = |hostile: &hir::ResolvedProgram| {
        let error = hir::validate(hostile).unwrap_err();
        assert_eq!(error.code, "SPX-H006", "{error:?}");
        error.message.to_string()
    };
    let instance = "generic function instance is not the exact template substitution";

    // A parameter, a local and a value that are copies of an owned text.
    let mut hostile = resolved.clone();
    hostile.function_instances[text].function.params[0].ownership = OwnershipMode::Value;
    // The call sees the parameter before the instance is compared.
    assert!(refused(&hostile).starts_with("argument ownership is incompatible"));
    let locals = |hostile: &mut hir::ResolvedProgram, ownership: OwnershipMode, value: bool| {
        let hir::ResolvedExprKind::Block { statements, .. } =
            &mut hostile.function_instances[text].function.body.kind
        else {
            panic!("block");
        };
        let ResolvedStatement::Let {
            binding,
            value: read,
            ..
        } = &mut statements[0]
        else {
            panic!("let");
        };
        let slot = if value {
            &mut read.ownership
        } else {
            &mut binding.ownership
        };
        assert_eq!(*slot, OwnershipMode::Own);
        *slot = ownership;
    };
    for value in [false, true] {
        let mut hostile = resolved.clone();
        locals(&mut hostile, OwnershipMode::Value, value);
        assert_eq!(refused(&hostile), instance);
    }
    // The template itself stays a template of copies.
    let mut hostile = resolved.clone();
    hostile.function_templates[0].params[0].ownership = OwnershipMode::Own;
    assert_eq!(
        refused(&hostile),
        "generic template `f` has invalid parameter identity or ownership"
    );
    // An instance under the name of another, and one for a record with a text.
    let owner = ResolvedType::Nominal {
        declaration: resolved
            .types
            .iter()
            .find(|item| item.name == "N")
            .unwrap()
            .id
            .clone(),
        arguments: Vec::new(),
    };
    for forged in [ResolvedType::I64, ResolvedType::Bytes, owner] {
        let mut hostile = resolved.clone();
        hostile.function_instances[text].type_arguments = vec![forged];
        hir::validate(&hostile).unwrap_err();
    }
}

/// `>=` directly after the type of a `let` is the end of the type and `=`.
#[test]
fn a_let_type_may_touch_its_equals_sign() {
    let compact = "module test.compact;\n@id(\"n\") fn n<T>(x: T) -> i64 { let v:Vec<T>=[x]; let mut w:Vec<T>=[]; vec_len<T>(v) as i64 }\n@id(\"main\") fn main() -> i64 { let a = 3; let b = 2; let v:Vec<i64>=[1, 2]; let o:Option<i64>=Some(4); let r:Result<i64, bool>=Ok(5); let more = a >= b && a>=b; if more { n(a) + vec_len<i64>(v) as i64 } else { 0 } }\n";
    let spaced = compact
        .replace(":Vec<T>=", ": Vec<T> = ")
        .replace(":Vec<i64>=", ": Vec<i64> = ")
        .replace(":Option<i64>=", ": Option<i64> = ")
        .replace(":Result<i64, bool>=", ": Result<i64, bool> = ")
        .replace("a>=b", "a >= b");
    let text = |source: &str| semaprax::format::canonical(&program(source));
    assert_eq!(text(compact), text(&spaced));
    assert!(
        text(compact).contains("let v: Vec<T> = vec_of<T>(x);"),
        "{}",
        text(compact)
    );
    assert_eq!(text(&text(compact)), text(compact));
    semaprax::check(compact, "compact.spx").unwrap();
    // A type that is not closed by `>=` is no type.
    for wrong in [
        "let v:Vec<Option<i64>=[];",
        "let v:i64>=1;",
        "let v:Vec<i64>>=[1];",
    ] {
        let source =
            format!("module test.wrong;\n@id(\"main\") fn main() -> i64 {{ {wrong} 1 }}\n");
        let error = semaprax::parse(&source, std::path::Path::new("wrong.spx")).unwrap_err();
        assert!(error.code.starts_with("SPX-P"), "{wrong}: {error:?}");
    }
}

/// Operators on `T`: each body is valid for the types that calls use.
const OPERATORS: &str = r#"module test.generic_operators;

@id("op.largest") fn largest<T>(a: T, b: T) -> T { if a > b { a } else { b } }
@id("op.total") fn total<T>(a: T, b: T, c: T) -> T { let mut sum = a + b; sum = sum + c; sum }
@id("op.rest") fn rest<T>(a: T, b: T) -> T { a % b }
@id("op.minus") fn minus<T>(a: T) -> T { -a }
@id("op.spread") fn spread<T>(a: T, b: T) -> T { if a <= b { b - a } else { a - b } }
@id("op.relay") fn relay<T>(a: T, b: T) -> T { largest<T>(a, b) }
@id("op.unused") fn unused<T>(a: T, b: T) -> T { a * b / a }
@id("op.sum") fn sum_of<T>(items: own Vec<T>, zero: T) -> T
{
    let mut sum = zero;
    for i in 0..vec_len<T>(items) { sum = sum + items[i]; }
    sum
}

@id("run.integers") fn run_integers() -> i64
{
    let items: Vec<i64> = [5, 6, 7];
    largest<i64>(3, 9) * 1000 + total<i64>(1, 2, 3) * 100 + rest<i64>(17, 5) * 10
        + minus<i64>(-4) + sum_of<i64>(items, 0)
}
@id("run.floats") fn run_floats() -> i64
{
    let mut good = 0;
    if largest<f64>(1.5, 2.5) == 2.5 { good += 1; }
    if total<f64>(0.5, 0.25, 0.25) == 1.0 { good += 1; }
    if minus<f64>(1.5) == -1.5 { good += 1; }
    if spread<f64>(1.0, 3.5) == 2.5 { good += 1; }
    let items: Vec<f64> = [0.5, 1.5];
    if sum_of<f64>(items, 0.0) == 2.0 { good += 1; }
    good
}
@id("run.others") fn run_others() -> i64
{
    let mut good = 0;
    if relay<char>('a', 'c') == 'c' { good += 1; }
    if largest<u8>(7u8, 200u8) == 200u8 { good += 1; }
    if spread<i32>(9i32, 4i32) == 5i32 { good += 1; }
    if rest<usize>(9usize, 4usize) == 1usize { good += 1; }
    good
}
@id("run.overflow") fn run_overflow() -> i64 { total<i64>(9223372036854775807, 1, 0) }
"#;

const OPERATORS_MAIN: &str = r#"
@id("app.main") fn main() -> i64 { run_integers() * 100 + run_floats() * 10 + run_others() }
"#;

const OPERATOR_CASES: &[(&str, &str, bool)] = &[
    ("run.integers", "ok|9642", false),
    ("run.floats", "ok|5", false),
    ("run.others", "ok|4", false),
    ("run.overflow", "semaprax.arithmetic.v1|1", false),
];

fn operators() -> String {
    [OPERATORS, OPERATORS_MAIN].concat()
}

#[test]
fn generic_operators_interpreter() {
    assert_roundtrip(&operators());
    assert_interpreter(&operators(), OPERATOR_CASES);
}

#[test]
fn generic_operators_native() {
    assert_native_settlement(&operators(), OPERATOR_CASES);
}

#[test]
fn generic_operators_core_wasm() {
    if let Some(result) = run_wasm(&operators(), "generic-operators") {
        assert_eq!(result.trim().trim_end_matches('n'), "964254");
    }
}

/// The type that lacks the operator is refused at the operator, whichever
/// generic function passes it on, and the help names the call.
#[test]
fn generic_operators_refuse_the_types_without_them() {
    let refused = |main: &str| {
        let source = format!("{OPERATORS}\n@id(\"main\") fn main() -> i64 {{ {main} }}\n");
        semaprax::check(&source, "refused.spx").unwrap_err()
    };
    for (main, code, call) in [
        (
            "if largest<bool>(true, false) { 1 } else { 0 }",
            "SPX-T208",
            "`largest<bool>`",
        ),
        (
            "if relay<bool>(true, false) { 1 } else { 0 }",
            "SPX-T208",
            "`largest<bool>`",
        ),
        (
            "if total<char>('a', 'b', 'c') == 'a' { 1 } else { 0 }",
            "SPX-T208",
            "`total<char>`",
        ),
        (
            "if rest<f64>(1.5, 1.0) == 0.5 { 1 } else { 0 }",
            "SPX-T208",
            "`rest<f64>`",
        ),
        (
            "if minus<u8>(1u8) == 1u8 { 1 } else { 0 }",
            "SPX-T206",
            "`minus<u8>`",
        ),
    ] {
        let rows = refused(main);
        assert!(!rows.is_empty(), "{main}");
        for row in &rows {
            assert_eq!(row.code, code, "{main}: {rows:?}");
            assert!(
                row.help.as_deref().unwrap().contains(call),
                "{main}: {rows:?}"
            );
        }
    }
}

/// The HIR validator leaves out only the types that no instance has: an
/// instance for `bool` that nothing checked is refused.
#[test]
fn a_forged_instance_without_the_operator_is_refused() {
    let source = "module test.forged;\n@id(\"f\") fn f<T>(a: T, b: T) -> bool { a > b }\n@id(\"g\") fn g<T>(a: T, b: T) -> bool { a == b }\n@id(\"main\") fn main() -> i64 { if f<i64>(1, 2) || g<bool>(true, false) { 1 } else { 0 } }\n";
    let resolved = hir::resolve(&program(source)).unwrap();
    hir::validate(&resolved).unwrap();
    let mut hostile = resolved.clone();
    let instance = hostile
        .function_instances
        .iter_mut()
        .find(|instance| instance.type_arguments == [ResolvedType::I64])
        .unwrap();
    instance.type_arguments = vec![ResolvedType::Bool];
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
    // The body of an instance that is valid for `bool` in place of one that is not.
    let mut hostile = resolved.clone();
    let template = hostile
        .function_instances
        .iter()
        .find(|instance| instance.type_arguments == [ResolvedType::I64])
        .unwrap()
        .template
        .clone();
    let instance = hostile
        .function_instances
        .iter_mut()
        .find(|instance| instance.type_arguments == [ResolvedType::Bool])
        .unwrap();
    instance.template = template;
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
}

/// Both operands have the type `T`: a literal on one side is refused whatever
/// the calls use, with the form to write.
#[test]
fn generic_type_arguments_operator_help() {
    let source = |body: &str| {
        format!(
            "module test.operators;\n@id(\"of\") fn of<T>(a: T, b: T) -> T {{ {body} }}\n\
             @id(\"main\") fn main() -> i64 {{ of<i64>(3, 9) }}\n"
        )
    };
    semaprax::check(&source("if a == b { a } else { b }"), "ok.spx").unwrap();
    semaprax::check(&source("if a > b { a } else { a % b }"), "ok.spx").unwrap();
    for (body, operator) in [("if a > 0 { a } else { b }", ">"), ("a + 1", "+")] {
        let refused = semaprax::check(&source(body), "refused.spx").unwrap_err();
        // The body is checked for eight scalars and refused once, for `T`.
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert_eq!(refused[0].code, "SPX-T208", "{refused:?}");
        assert_eq!(
            refused[0].message,
            format!("operator `{operator}` expects `T` operands")
        );
        assert_eq!(
            refused[0].help.as_deref(),
            Some(
                format!(
                    "`a` has the generic type `T`, and `{operator}` needs a `T` on both sides: a \
                     literal or an `i64` is not one, so take the other value as a parameter, as in \
                     `fn above<T>(value: T, limit: T)`"
                )
                .as_str()
            )
        );
    }
    let element = "module test.elements;\n@id(\"of\") fn of<T>(items: borrow Vec<T>) -> bool { items[0] > 0 }\n@id(\"main\") fn main() -> i64 { 1 }\n";
    let refused = semaprax::check(element, "refused.spx").unwrap_err();
    assert_eq!(refused.len(), 1, "{refused:?}");
    let help = refused[0].help.as_deref().unwrap();
    assert!(
        help.starts_with("an element of `items` has the generic type `T`"),
        "{help}"
    );
    // The same refusal outside a generic body keeps its row without this help.
    let plain =
        "module test.plain;\n@id(\"main\") fn main() -> i64 { if true < false { 1 } else { 0 } }\n";
    let refused = semaprax::check(plain, "plain.spx").unwrap_err();
    assert_eq!(refused[0].code, "SPX-T208", "{refused:?}");
    assert_eq!(refused[0].help, None);
}

/// A vector of `T` without a mode is one row with the forms to write; both
/// forms verify.
#[test]
fn generic_type_arguments_vector_help() {
    let source = |items: &str| {
        format!(
            "module test.vectors;\n@id(\"first\") fn first_or<T>(items: {items}, fallback: T) -> T\n\
             {{ if vec_len<T>(items) == 0usize {{ fallback }} else {{ items[0] }} }}\n\
             @id(\"main\") fn main() -> i64 {{ let full: Vec<i64> = [4, 5]; first_or<i64>(full, 7) }}\n"
        )
    };
    semaprax::check(&source("own Vec<T>"), "ok.spx").unwrap();
    semaprax::check(&source("borrow Vec<T>"), "ok.spx").unwrap();
    let refused = semaprax::check(&source("Vec<T>"), "refused.spx").unwrap_err();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].code, "SPX-T224", "{refused:?}");
    assert_eq!(
        refused[0].help.as_deref(),
        Some(
            "a vector of `T` holds Copy scalars and is lent or handed over: write `items: \
             borrow Vec<T>` to read the vector of the caller in place, or `items: own Vec<T>` \
             to take it"
        )
    );
}

/// The result of `pick<f64>(…)` is the `f64` the call spells, so
/// `string_from_f64` takes it directly and through an inferred `let`.
#[test]
fn generic_type_arguments_spelled_result() {
    let source = |main: &str| {
        format!(
            "module test.spelled;\n\
             @id(\"pick\") fn pick<T>(a: T, b: T, first: bool) -> T {{ if first {{ a }} else {{ b }} }}\n\
             @id(\"two\") fn two<T, U>(a: T, b: U) -> U {{ b }}\n\
             @id(\"main\") fn main() -> i64 {{ {main} }}\n"
        )
    };
    for main in [
        "let text: string = string_from_f64(pick<f64>(2.5, 1.5, true)); string_len(text)",
        "let b = pick<f64>(2.5, 1.5, true); let text: string = string_from_f64(b); string_len(text)",
        "let b = two<i64, f64>(1, 1.5); let text: string = string_from_f64(b); string_len(text)",
        // Without type arguments the first argument of type `T` spells it.
        "let b = pick(2.5, 1.5, true); let text: string = string_from_f64(b); string_len(text)",
        "let text: string = string_from_f64(two(1, 1.5)); string_len(text)",
    ] {
        semaprax::check(&source(main), "ok.spx").unwrap();
    }
}

/// Width eight would require 16,777,216 scalar combinations if eagerly
/// expanded. Only calls, including the forwarded permutation, create instances.
const WIDE: &str = r#"module test.wide;
@id("wide.third") fn third<A, B, C>(a: A, b: B, c: C) -> C { c }
@id("wide.rotate") fn rotate<X, Y, Z>(x: X, y: Y, z: Z) -> X {
    third<Y, Z, X>(y, z, x)
}
@id("wide.final") fn eighth<A, B, C, D, E, F, G, H>(
    a: A, b: B, c: C, d: D, e: E, f: F, g: G, h: H
) -> H { h }
@id("wide.unused") fn unused<X, Y, Z>(x: X, y: Y, z: Z) -> Y { y }
@id("app.main") fn main() -> i64 {
    let a = rotate(20, true, 3u8);
    let b = rotate<i64, bool, u8>(21, false, 4u8);
    a + b + eighth(0, 1i32, 2u8, 3usize, 'a', 1.5f32, 2.5, 1)
}
"#;

#[test]
fn wide_generic_calls_only_materialize_the_ordered_demand() {
    assert_roundtrip(WIDE);
    let mut resolved = hir::resolve(&program(WIDE)).unwrap();
    assert_eq!(resolved.function_templates.len(), 4);
    assert_eq!(resolved.function_instances.len(), 3);
    let third = resolved
        .function_instances
        .iter_mut()
        .find(|instance| instance.template.as_str() == "wide.third")
        .unwrap();
    assert_eq!(
        third.type_arguments,
        [ResolvedType::Bool, ResolvedType::U8, ResolvedType::I64]
    );
    third.type_arguments.swap(0, 1);
    assert_eq!(hir::validate(&resolved).unwrap_err().code, "SPX-H006");
    super::printing_web::default_prints(WIDE, 42, "");
}

#[test]
fn wide_generic_calls_check_unused_templates_and_actual_transitive_operands() {
    // All-i64 alone would miss the mixup between X and Y in an unused body.
    let mixed = WIDE.replace("-> Y { y }", "-> Y { x }");
    assert!(semaprax::check(&mixed, "mixed.spx").is_err());
    let missing = WIDE.replace("-> Y { y }", "-> Y { missing }");
    let rows = semaprax::check(&missing, "missing.spx").unwrap_err();
    assert!(rows.iter().any(|d| d.code == "SPX-T202"), "{rows:?}");

    let invalid = r#"module test.bad;
@id("wide.cmp") fn greater<A, B, C>(a: A, b: B, c: C, d: C) -> bool { c > d }
@id("wide.relay") fn relay<T>(value: T) -> bool { greater(1u8, 'a', value, value) }
@id("main") fn main() -> i64 { if relay(true) { 1 } else { 0 } }
"#;
    let rows = semaprax::check(invalid, "operator.spx").unwrap_err();
    assert!(
        rows.iter().any(|d| d.code == "SPX-T208"
            && d.help
                .as_deref()
                .is_some_and(|h| h.contains("greater<u8, char, bool>"))),
        "{rows:?}"
    );

    let too_many = WIDE
        .replace("G, H>", "G, H, I>")
        .replace("g: G, h: H", "g: G, h: H, i: I");
    let rows = semaprax::check(&too_many, "arity.spx").unwrap_err();
    assert!(rows.iter().any(|d| d.code == "SPX-T224"), "{rows:?}");
}
