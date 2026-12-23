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
    // Records have no `==`.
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

/// An operator on `T` is refused in the body with the scalar types that lack
/// it and the form to write; `==` on `T` stays admitted.
#[test]
fn generic_type_arguments_operator_help() {
    let source = |body: &str| {
        format!(
            "module test.operators;\n@id(\"of\") fn of<T>(a: T, b: T) -> T {{ {body} }}\n\
             @id(\"main\") fn main() -> i64 {{ of<i64>(3, 9) }}\n"
        )
    };
    semaprax::check(&source("if a == b { a } else { b }"), "ok.spx").unwrap();
    for (body, operator, lacking, example) in [
        (
            "if a > b { a } else { b }",
            ">",
            "`bool` has",
            "fn larger(a: i64, b: i64) -> i64 { if a > b { a } else { b } }",
        ),
        (
            "a + b",
            "+",
            "`bool` and `char` have",
            "fn combine(a: i64, b: i64) -> i64 { a + b }",
        ),
        (
            "a % b",
            "%",
            "`bool`, `char`, `f32` and `f64` have",
            "fn combine(a: i64, b: i64) -> i64 { a % b }",
        ),
    ] {
        let refused = semaprax::check(&source(body), "refused.spx").unwrap_err();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert_eq!(refused[0].code, "SPX-T208", "{refused:?}");
        assert_eq!(
            refused[0].help.as_deref(),
            Some(
                format!(
                    "`a` has the generic type `T`, and this body is checked for every scalar \
                     type, of which {lacking} no `{operator}`: `==` and `!=` work on `T`; for \
                     `{operator}` write the function once per type, as in `{example}`"
                )
                .as_str()
            )
        );
    }
    // The same refusal outside a generic body keeps its row without this help.
    let plain =
        "module test.plain;\n@id(\"main\") fn main() -> i64 { if true < false { 1 } else { 0 } }\n";
    let refused = semaprax::check(plain, "plain.spx").unwrap_err();
    assert_eq!(refused[0].code, "SPX-T208", "{refused:?}");
    assert_eq!(refused[0].help, None);
}

/// A vector of `T` that is not passed by ownership is one row with the form to
/// write; the owned form verifies.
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
    for items in ["Vec<T>", "borrow Vec<T>"] {
        let refused = semaprax::check(&source(items), "refused.spx").unwrap_err();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert_eq!(refused[0].code, "SPX-T224", "{refused:?}");
        assert_eq!(
            refused[0].help.as_deref(),
            Some(
                "a vector of `T` is passed by ownership and holds Copy scalars: write `items: \
                 own Vec<T>`; to read the vector of the caller in place, write the function for \
                 one element type, as in `items: borrow Vec<i64>`"
            )
        );
    }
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
    ] {
        semaprax::check(&source(main), "ok.spx").unwrap();
    }
    // Without the type argument the file does not spell the type.
    let refused = semaprax::check(
        &source(
            "let b = pick(2.5, 1.5, true); let text: string = string_from_f64(b); string_len(text)",
        ),
        "refused.spx",
    )
    .unwrap_err();
    assert_eq!(refused[0].code, "SPX-T203", "{refused:?}");
}
