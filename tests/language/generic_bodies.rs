//! Local updates and loops in the body of a generic function, and the located
//! refusal of the statements that such a body does not admit (#2986).
use super::owned_text_loop_exits::{
    assert_core_wasm, assert_interpreter, assert_native_settlement, assert_roundtrip, program,
};
use super::payload_free_variants::run_wasm;
use semaprax::hir::{self, ResolvedExpr, ResolvedExprKind, ResolvedStatement, ResolvedType};

const SCALARS: &str = r#"module test.generic_bodies;

@id("body.last")
fn last<T>(x: T, y: T, n: i64) -> T
{
    let mut kept = x;
    let mut i = 0;
    while i < n { i += 1; if i == 2 { kept = y; } }
    kept
}

@id("body.sum")
fn sum<T>(x: T, n: i64) -> i64
    requires n >= 0
    ensures result >= 0
{
    let mut total = 0;
    for i in 0..n { let mut j = 0; while j < i { total += j; j += 1; } }
    total
}

@id("body.scalars")
fn scalars<T, U>(x: T, y: U, n: i64) -> i64
{
    let mut small = 0u8;
    let mut real = 1.5;
    let mut size = 2usize;
    let mut letter = 'a';
    let mut yes = false;
    if n > 1 { small = 7u8; real = 2.5; size += 1usize; letter = 'b'; yes = true; }
    if small == 7u8 && real > 2.0 && size == 3usize && letter == 'b' && yes { 1 } else { 0 }
}

@id("run.last") fn run_last() -> i64 { if last<bool>(false, true, 5) { last<i64>(1, 7, 3) } else { 0 } }
@id("run.first") fn run_first() -> i64 { last<i64>(4, 7, 1) }
@id("run.sum") fn run_sum() -> i64 { sum<bool>(true, 5) * 100 + sum<i64>(1, 0) }
@id("run.scalars") fn run_scalars() -> i64 { scalars<i64, bool>(1, true, 2) * 10 + scalars<bool, i64>(true, 1, 1) }

@id("app.main") fn main() -> i64 { ((run_last() * 10 + run_first()) * 10000 + run_sum()) * 100 + run_scalars() }
"#;

/// Texts and owned elements. The text profile of Core Wasm has no vectors; the
/// loop over one runs there in `owned_data::generic_owned_function_runtime`.
const OWNED: &str = r#"@id("body.text")
fn text<T>(x: T, n: i64) -> i64
{
    let mut line = "";
    for i in 0..n { if i != 1 { line += "ab"; } }
    let mut letters = 0;
    for c in line { if c == 'b' { letters += 1; } }
    letters * 10 + 12 / (n - 2)
}

@id("body.items")
fn items<T>(xs: own Vec<T>, x: T, n: i64) -> i64
{
    let mut all = xs;
    let mut i = 0;
    while i < n { all = vec_push<T>(all, x); i += 1; }
    vec_len<T>(all) as i64
}

@id("body.list")
fn list<T>(x: T, y: T, fail: i64) -> i64
{
    let few: Vec<T> = [x, y, x];
    let none: Vec<T> = [];
    let one = vec_of<T>(vec_get<T>(few, 2usize));
    let size = 6 / (fail - 2);
    (vec_len<T>(few) * 100usize + vec_len<T>(one) * 10usize + vec_len<T>(none)) as i64 + size
}

@id("body.outer")
fn outer<T>(x: T, n: i64) -> i64
    requires string_len(helper(n)) > 0
{
    let mut all = "";
    for i in 0..n { all += helper(i); }
    text<T>(x, 3) - string_len(all) * 3
}

@id("body.helper")
fn helper(n: i64) -> string { if n == 0 { "-" } else { "+" } }

// A guard that returns before the rest of the body is a value of the body.
@id("body.guards")
fn guards<T>(x: T, y: T, n: i64) -> T
{
    if n < 0 { return y; }
    let note = string_from_i64(n);
    if string_len(note) > 1 { return x; }
    let mut kept = x;
    for i in 0..n { kept = y; }
    if n > 3 { return x; }
    kept
}

@id("run.guards") fn run_guards() -> i64 {
    guards<i64>(1, 2, 0 - 1) * 1000 + guards<i64>(1, 2, 0) * 100 + guards<i64>(1, 2, 2) * 10 + guards<i64>(1, 2, 4) + guards<i64>(0, 9, 12)
}
@id("run.nested") fn run_nested() -> i64 { outer<i64>(1, 3) + outer<bool>(true, 1) }
@id("run.text") fn run_text() -> i64 { text<i64>(1, 4) }
@id("run.text-failure") fn run_text_failure() -> i64 { text<bool>(true, 2) }
@id("run.list") fn run_list() -> i64 { list<f64>(1.5, 2.5, 3) + list<bool>(true, false, 5) }
@id("run.list-failure") fn run_list_failure() -> i64 { list<char>('a', 'b', 2) }
@id("run.items") fn run_items() -> i64 { items<char>(vec_with_capacity<char>(3usize), 'a', 3) }
@id("run.items-failure") fn run_items_failure() -> i64 { items<u8>(vec_with_capacity<u8>(1usize), 1u8, 3) }
"#;

fn source() -> String {
    [SCALARS, OWNED].concat()
}

const CASES: &[(&str, &str, bool)] = &[
    ("run.last", "ok|7", true),
    ("run.first", "ok|4", true),
    ("run.sum", "ok|1000", true),
    ("run.scalars", "ok|10", true),
    ("run.text", "ok|36", true),
    ("run.text-failure", "semaprax.arithmetic.v1|4", true),
    ("run.guards", "ok|2121", true),
    ("run.nested", "ok|52", true),
    ("run.list", "ok|628", false),
    ("run.list-failure", "semaprax.arithmetic.v1|4", false),
    ("run.items", "ok|3", false),
    ("run.items-failure", "semaprax.vec.v1|1", false),
];

#[test]
fn generic_bodies_roundtrip() {
    assert_roundtrip(&source());
}

#[test]
fn generic_bodies_interpreter() {
    assert_interpreter(&source(), CASES);
}

/// A program that prints calls generic functions too, and these a function that
/// returns a text.
#[test]
fn a_program_that_prints_calls_generic_functions_on_both_lanes() {
    let source = r#"module test.generic_print;
permit { process.stdout.write }
@id("sign") fn sign(n: i64) -> string { if n == 0 { "-" } else { "+" } }
@id("width") fn width<T>(x: T, n: i64) -> i64 { let mut all = ""; for i in 0..n { all += sign(i); } string_len(all) }
@id("same") fn same<T>(x: T) -> T { x }
@id("main") fn main() -> i64 uses { process.stdout.write } { println(string_from_i64(width<bool>(true, 3) * 10 + same<i64>(4))); 0 }
"#;
    let root = crate::temp_dir::TempDir::new("generic-print");
    let path = root.path().join("print.spx");
    std::fs::write(&path, source).unwrap();
    let native = std::process::Command::new("clang")
        .arg("--version")
        .output()
        .is_ok();
    for lane in [&[][..], &["--native"][..]] {
        if !lane.is_empty() && !native {
            continue;
        }
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("run")
            .arg(&path)
            .args(lane)
            .output()
            .unwrap();
        assert_eq!(
            (
                output.status.code(),
                String::from_utf8_lossy(&output.stdout).as_ref(),
                String::from_utf8_lossy(&output.stderr).as_ref()
            ),
            (Some(0), "34\n0\n", ""),
            "{lane:?}"
        );
    }
}

#[test]
fn generic_bodies_native_settlement() {
    assert_native_settlement(&source(), CASES);
}

#[test]
fn generic_bodies_core_wasm_text_profile() {
    assert_core_wasm(&source(), CASES);
}

#[test]
fn generic_bodies_core_wasm() {
    if let Some(result) = run_wasm(SCALARS, "generic-bodies") {
        assert_eq!(result.trim().trim_end_matches('n'), "74100010");
    }
}

/// Where a generic body is refused: by the checks of the source, or by the
/// closed profile of the resolved template. `semaprax check` runs both.
#[derive(Debug, Eq, PartialEq)]
enum Stage {
    Source,
    Template,
}

/// The first statement or value that a generic body does not admit: who
/// refuses it, the text of the source at the reported position and the reason.
fn refusal(declarations: &str, signature: &str, body: &str) -> (Stage, String, String) {
    let source = format!(
        "module test.generic_refusal;\n{declarations}\n@id(\"f\") fn f<T>{signature} {{ {body} }}\n@id(\"main\") fn main() -> i64 {{ 0 }}\n"
    );
    let (stage, mut errors) = match semaprax::check(&source, "refusal.spx") {
        Err(errors) => (Stage::Source, errors),
        Ok(checked) => (Stage::Template, hir::resolve(&checked).unwrap_err()),
    };
    let error = errors.remove(0);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(error.code, "SPX-T226", "{body}: {error:?}");
    assert_eq!(error.path.as_deref(), Some("refusal.spx"));
    let help = error.help.as_deref().unwrap();
    assert!(help.contains("function without type parameters"), "{help}");
    let span = error.span.unwrap();
    let reason = match stage {
        Stage::Source => "generic function `f` ",
        Stage::Template => "generic function `f` cannot use this statement: ",
    };
    let message = error.message.strip_prefix(reason);
    (
        stage,
        source[span.start..span.end].to_owned(),
        message.unwrap_or_else(|| panic!("{error:?}")).to_owned(),
    )
}

const SCALAR: &str = "(x: T, n: i64) -> i64";
const OUTSIDE: &str = "uses an expression outside the direct-scalar slice";

#[test]
fn exits_of_a_generic_body_are_refused_where_they_stand() {
    for (body, at) in [
        ("while true { break; } n", "break"),
        (
            "let mut i = 0; while true { i += 1; if i > n { break; } } i",
            "break",
        ),
        (
            "let mut i = 0; while i < n { i += 1; if i == 2 { continue; } } i",
            "continue",
        ),
        (
            "let mut i = 0; while true { i += 1; if i > 1 { if i > 2 { return i; } } } i",
            "return i",
        ),
        ("for i in 0..n { break; } n", "break"),
        (
            "for i in 0..n { if i > 1 { if i > 2 { continue; } } } n",
            "continue",
        ),
        ("for i in 0..n { if i > 1 { return i; } } n", "return i"),
        ("if n > 1 { return 3; } else { 4 }", "return 3"),
        // The generic scalar profile has no `match`, so an exit in one is
        // refused with the whole `match`.
        ("match n { 1 => { return 1; }, _ => 2, }", "match n"),
        (
            "let mut i = 0; while true { i += 1; match i { 1 => { break; }, _ => 0, } } i",
            "match i",
        ),
    ] {
        let (stage, found, message) = refusal("", SCALAR, body);
        assert_eq!(
            (stage, message.as_str()),
            (Stage::Source, OUTSIDE),
            "{body}"
        );
        if at.starts_with("match") {
            assert!(found.starts_with(at), "{body}: {found}");
        } else {
            assert_eq!(found.trim_end_matches(';'), at, "{body}");
        }
    }
    // A relay of an owned record may take one apart with `match`.
    let (stage, found, message) = refusal(
        RECORD,
        "(r: own R<Bytes, T>, n: i64) -> R<Bytes, T>",
        "match own r { R { v, s } => { if n > 1 { return R<Bytes, T> { v: v, s: s }; } else { R<Bytes, T> { v: v, s: s } } }, }",
    );
    assert_eq!((stage, message.as_str()), (Stage::Source, OUTSIDE));
    assert!(found.starts_with("return R<Bytes, T>"), "{found}");
}

const RECORD: &str = "@id(\"r\") record R<A, B> { @id(\"r.v\") v: A, @id(\"r.s\") s: B }";

#[test]
fn other_statements_of_a_generic_body_are_refused_with_their_reason() {
    let pair = "@id(\"p\") record P { @id(\"p.b\") b: i64 }\n@id(\"mk\") fn mk() -> P { P { b: 1 } }\n@id(\"list\") fn list() -> Vec<i64> { vec_of<i64>(1, 2) }\n@id(\"view\") fn view(b: borrow Slice<u8>) -> i64 { 1 }";
    let outside_type = |ty: &str| {
        format!("a value of type `{ty}` is not available in the body of a generic function with this signature")
    };
    let source = |at: &str| (Stage::Source, at.to_owned(), OUTSIDE.to_owned());
    let template = |at: &str, message: &str| (Stage::Template, at.to_owned(), message.to_owned());
    for (body, expected) in [
        ("let a = [1u8; 4]; n", source("[1u8; 4]")),
        ("let p = P { b: 1 }; n", source("P { b: 1 }")),
        // Only the resolved template knows these: the type of a value, and the
        // operations that no instance of the function could receive.
        (
            "let k = n; let v = vec_with_capacity<i64>(4usize); k",
            template(
                "let v = vec_with_capacity<i64>(4usize);",
                &outside_type("Vec<i64>"),
            ),
        ),
        (
            "let v = list(); n",
            template("let v = list();", &outside_type("Vec<i64>")),
        ),
        (
            "let p = mk(); n",
            template("let p = mk();", &outside_type("P")),
        ),
        (
            "let s = \"a\"; view(str_as_bytes(string_as_str(s)))",
            template(
                "view(str_as_bytes(string_as_str(s)))",
                &outside_type("Slice<u8>"),
            ),
        ),
        (
            "let s = string_format(\"{}\", n); n",
            template(
                "let s = string_format(\"{}\", n);",
                "generic templates cannot construct literal formats or scoped vector reads",
            ),
        ),
    ] {
        let (stage, found, message) = refusal(pair, SCALAR, body);
        assert_eq!(
            (stage, found.trim_end_matches(';').to_owned(), message),
            (
                expected.0,
                expected.1.trim_end_matches(';').to_owned(),
                expected.2
            ),
            "{body}"
        );
    }
    let (stage, _, message) = refusal(
        RECORD,
        "(r: own R<Bytes, T>, n: i64) -> R<Bytes, T>",
        "let k = match n { 1 => 2, _ => 3, }; r",
    );
    assert_eq!(
        (stage, message.as_str()),
        (
            Stage::Template,
            "generic record match must have one complete unguarded arm"
        )
    );
}

/// A relay of an owned value builds no collection, neither of a fixed element
/// type nor of its type parameter, which once ended in "unresolved type `T`".
/// Every built-in with a type argument has an ordinary, located refusal.
#[test]
fn collections_in_a_relay_are_refused_where_they_stand() {
    let choice = "@id(\"c\") variant C<A, B> { @id(\"c.y\") Y { @id(\"c.y.v\") v: A, @id(\"c.y.s\") s: B }, @id(\"c.n\") N { @id(\"c.n.s\") s: B } }";
    // `T` may be `Bytes` only in the last one.
    let relays = [
        (RECORD, "(r: own R<Bytes, T>, x: T) -> R<Bytes, T>", true),
        (choice, "(r: own C<Bytes, T>, x: T) -> C<Bytes, T>", true),
        (
            "",
            "(r: own Result<T, Bytes>, n: i64) -> Result<T, Bytes>",
            true,
        ),
        (
            "",
            "(r: own Result<Bytes, T>, n: i64) -> Result<Bytes, T>",
            false,
        ),
    ];
    let new = "vec_with_capacity<T>(1usize)";
    let vector = |name: &str| format!("vector operation `{name}` has an inadmissible element type");
    let nested = format!("box_new<Vec<T>>({new})");
    let iterator = format!("vec_into_iter<T>({new})");
    // The first two take no value of type `T`, the others need the parameter.
    let calls = [
        (new, vector("vec_with_capacity"), false),
        (
            iterator.as_str(),
            "iterator elements must be concrete Copy scalars".to_owned(),
            false,
        ),
        ("vec_of<T>(x, x)", vector("vec_with_capacity"), true),
        (
            "box_new<T>(x)",
            "box operation `box_new` has an inadmissible element type".to_owned(),
            true,
        ),
    ];
    for (declarations, signature, scalar) in relays {
        for (call, reason, needs_value) in &calls {
            if scalar {
                if *needs_value && !signature.contains("x: T") {
                    continue;
                }
                let source = format!("module test.relay;\n{declarations}\n@id(\"f\") fn f<T>{signature} {{ let v = {call}; r }}\n@id(\"main\") fn main() -> i64 {{ 0 }}\n");
                let resolved = hir::resolve(&program(&source)).unwrap();
                hir::validate(&resolved).unwrap();
                continue;
            }
            if *needs_value {
                continue;
            }
            let (stage, found, message) =
                refusal(declarations, signature, &format!("let v = {call}; r"));
            assert_eq!(
                (stage, found.as_str(), &message),
                (Stage::Template, *call, reason),
                "{signature}"
            );
        }
        // The other built-ins and constructions keep their own refusals.
        for (body, code) in [
            (nested.as_str(), "SPX-T285"),
            ("map_new<i64, T>(1usize)", "SPX-T274"),
            ("map_new<T, i64>(1usize)", "SPX-T274"),
            ("set_new<T>(1usize)", "SPX-T274"),
            ("list_nil<T>()", "SPX-T291"),
            ("Option<T>::None {}", "SPX-T226"),
        ] {
            let source = format!("module test.relay;\n{declarations}\n@id(\"f\") fn f<T>{signature} {{ let v = {body}; r }}\n@id(\"main\") fn main() -> i64 {{ 0 }}\n");
            let refused = semaprax::check(&source, "relay.spx")
                .and_then(|checked| hir::resolve(&checked))
                .unwrap_err();
            assert_eq!(refused[0].code, code, "{signature} {body}: {refused:?}");
            assert!(refused[0].span.is_some(), "{refused:?}");
        }
    }
    // A vector of vectors is refused in every generic function.
    let (stage, _, message) = refusal("", SCALAR, "let v = vec_with_capacity<Vec<T>>(1usize); n");
    assert_eq!(
        (stage, message),
        (Stage::Template, vector("vec_with_capacity"))
    );
}

/// The refusal of the resolved template is part of `semaprax check`, not only
/// of a build.
#[test]
fn the_command_line_check_refuses_a_fixed_element_type() {
    let source = "module test.generic_check;\n@id(\"f\") fn f<T>(x: T) -> i64 { let v = vec_with_capacity<i64>(4usize); 1 }\n@id(\"main\") fn main() -> i64 { 0 }\n";
    let root = crate::temp_dir::TempDir::new("generic-check");
    let path = root.path().join("fixed.spx");
    std::fs::write(&path, source).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(&path)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("SPX-T226") && text.contains("a value of type `Vec<i64>`"),
        "{text}"
    );
}

const FORGED: &str = r#"module test.generic_forged;
@id("body.forged") fn forged<T>(x: T, y: T, n: i64) -> T
{
    let mut kept = x;
    let mut i = 0;
    while i < n { let mut step = 1; step += 0; i += step; if i == 2 { kept = y; } }
    i = 1;
    kept
}
@id("app.main") fn main() -> i64 { forged<i64>(1, 2, 3) }
"#;

fn statements(expression: &mut ResolvedExpr) -> &mut Vec<ResolvedStatement> {
    let ResolvedExprKind::Block { statements, .. } = &mut expression.kind else {
        panic!("block");
    };
    statements
}

fn loop_parts(body: &mut ResolvedExpr) -> (&mut ResolvedExpr, &mut ResolvedExpr) {
    let ResolvedStatement::While {
        condition, body, ..
    } = &mut statements(body)[2]
    else {
        panic!("loop");
    };
    (condition, body)
}

/// The update and the loop that source checks admit are still proved for the
/// template itself and for each admitted type argument.
#[test]
fn a_forged_generic_body_is_refused_with_its_reason() {
    let resolved = hir::resolve(&program(FORGED)).unwrap();
    hir::validate(&resolved).unwrap();
    let refused = |hostile: &hir::ResolvedProgram| {
        let error = hir::validate(hostile).unwrap_err();
        assert_eq!(error.code, "SPX-H006", "{error:?}");
        error.message.to_string()
    };
    let forge = |change: &dyn Fn(&mut ResolvedExpr)| {
        let mut hostile = resolved.clone();
        change(&mut hostile.function_templates[0].body);
        refused(&hostile)
    };
    let mut found = Vec::new();
    // The target of the update in the loop is no longer mutable.
    found.push(forge(&|body| {
        let ResolvedStatement::Let { mutable, .. } = &mut statements(body)[0] else {
            panic!("binding");
        };
        *mutable = false;
    }));
    // The target is declared with another type than its value.
    found.push(forge(&|body| {
        let ResolvedStatement::Let { binding, .. } = &mut statements(body)[0] else {
            panic!("binding");
        };
        binding.ty = ResolvedType::I64;
    }));
    // The condition is the counter itself.
    found.push(forge(&|body| {
        let (condition, _) = loop_parts(body);
        let ResolvedExprKind::Binary { left, .. } = &condition.kind else {
            panic!("comparison");
        };
        let left = left.as_ref().clone();
        *condition = left;
    }));
    // The update names a field of its target.
    found.push(forge(&|body| {
        let ResolvedStatement::Assign { field, .. } = &mut statements(body)[3] else {
            panic!("update");
        };
        *field = Some(hir::DeclarationId::new("body.field"));
    }));
    // The update after the loop names the local of the loop body.
    found.push(forge(&|body| {
        let (_, inner) = loop_parts(body);
        let ResolvedStatement::Let { binding: local, .. } = &statements(inner)[0] else {
            panic!("local");
        };
        let local = local.clone();
        let ResolvedStatement::Assign { binding, .. } = &mut statements(body)[3] else {
            panic!("update");
        };
        *binding = local;
    }));
    // The update stores a value of another type.
    found.push(forge(&|body| {
        let ResolvedStatement::Assign { value, .. } = &mut statements(body)[3] else {
            panic!("update");
        };
        value.ty = ResolvedType::Bool;
    }));
    // The body of the loop ends in an exit that source never gives a template.
    for kind in [hir::LexicalExitKind::Break, hir::LexicalExitKind::Return] {
        found.push(forge(&|body| {
            let owner =
                hir::FunctionExecutionId::Monomorphic(hir::DeclarationId::new("body.forged"));
            let (condition, inner) = loop_parts(body);
            let target = match kind {
                hir::LexicalExitKind::Return => hir::ControlTarget::Function(owner),
                _ => hir::ControlTarget::Loop {
                    owner,
                    site: condition.id.clone(),
                },
            };
            let ResolvedExprKind::Block { tail, .. } = &mut inner.kind else {
                panic!("loop body");
            };
            tail.kind = ResolvedExprKind::LexicalExit {
                kind,
                target,
                value: None,
            };
            tail.ty = ResolvedType::Never;
        }));
    }
    // An instance that is no longer the substitution of its template.
    let mut hostile = resolved.clone();
    let ResolvedStatement::Assign { value, .. } =
        &mut statements(&mut hostile.function_instances[0].function.body)[3]
    else {
        panic!("update");
    };
    value.kind = ResolvedExprKind::Int(2);
    found.push(refused(&hostile));
    assert_eq!(
        found,
        [
            "generic assignment target is not its mutable declaration",
            "generic template binding is not canonical",
            "generic loop requires bool condition and block body",
            "a field of a record cannot be assigned inside a generic function",
            "generic assignment target is out of scope",
            "generic assignment value differs from its target in type or ownership",
            "legacy while cannot contain lexical exit authority",
            "legacy while cannot contain lexical exit authority",
            "generic function instance is not the exact template substitution",
        ]
    );
}

/// A list literal in an instance has the element type of the type argument, in
/// the marker and in each generated step. A forged one is refused, also when
/// all of its parts agree with each other.
#[test]
fn a_forged_element_type_of_a_generic_list_is_refused() {
    let source = "module test.forged_list;\n@id(\"f\") fn f<T>(x: T) -> i64 { let v = vec_of<T>(); vec_len<T>(v) as i64 }\n@id(\"main\") fn main() -> i64 { f<i64>(1) }\n";
    let resolved = hir::resolve(&program(source)).unwrap();
    hir::validate(&resolved).unwrap();
    assert_eq!(
        resolved.function_instances[0].type_arguments,
        [ResolvedType::I64]
    );
    // The type of the literal, whose only argument is the element type.
    let retype = |ty: &mut ResolvedType, element: &ResolvedType| {
        let ResolvedType::Nominal { arguments, .. } = ty else {
            panic!("vector type");
        };
        *arguments = vec![element.clone()];
    };
    let forge_all = |body: &mut ResolvedExpr, forged: &ResolvedType| {
        let ResolvedStatement::Let { binding, value, .. } = &mut statements(body)[0] else {
            panic!("list");
        };
        retype(&mut binding.ty, forged);
        retype(&mut value.ty, forged);
        let ResolvedExprKind::VecConstructor {
            element,
            statements,
            tail,
            ..
        } = &mut value.kind
        else {
            panic!("literal");
        };
        *element = forged.clone();
        retype(&mut tail.ty, forged);
        let ResolvedStatement::Let { binding, value, .. } = &mut statements[0] else {
            panic!("capacity");
        };
        retype(&mut binding.ty, forged);
        retype(&mut value.ty, forged);
        let ResolvedExprKind::Call { type_arguments, .. } = &mut value.kind else {
            panic!("capacity call");
        };
        *type_arguments = vec![forged.clone()];
    };
    let forge_marker = |body: &mut ResolvedExpr| {
        let ResolvedStatement::Let { value, .. } = &mut statements(body)[0] else {
            panic!("list");
        };
        let ResolvedExprKind::VecConstructor { element, .. } = &mut value.kind else {
            panic!("literal");
        };
        *element = ResolvedType::Bool;
    };
    let refused = |hostile: &hir::ResolvedProgram| {
        let error = hir::validate(hostile).unwrap_err();
        assert_eq!(error.code, "SPX-H006", "{error:?}");
        error.message.to_string()
    };
    let instance = "generic function instance is not the exact template substitution";
    // Written back unchanged, the parts are the instance: the forgery below
    // differs in the element type only.
    let mut same = resolved.clone();
    forge_all(
        &mut same.function_instances[0].function.body,
        &ResolvedType::I64,
    );
    hir::validate(&same).unwrap();
    let mut hostile = resolved.clone();
    forge_all(
        &mut hostile.function_instances[0].function.body,
        &ResolvedType::Bool,
    );
    assert_eq!(refused(&hostile), instance);
    let mut hostile = resolved.clone();
    forge_marker(&mut hostile.function_instances[0].function.body);
    assert_eq!(refused(&hostile), instance);
    // The marker of the template itself.
    let mut hostile = resolved.clone();
    forge_marker(&mut hostile.function_templates[0].body);
    assert_eq!(
        refused(&hostile),
        "resolved Vec constructor expansion disagrees"
    );
}

/// In a relay of `Result<Bytes, T>`, `T` may be `Bytes`. A local of type `T`
/// would then be an owner held by value, so no body may obtain one: the error
/// is never taken out, a call that returns a `T` is refused, and the relay whose
/// success is a `T` does not take `Bytes` for it.
#[test]
fn a_result_relay_never_holds_bytes_by_value() {
    let helper = "@id(\"first\") fn first<U>(n: i64) -> U { let v = vec_with_capacity<U>(1usize); vec_get<U>(v, 0usize) }";
    let source = |signature: &str, body: &str, main: &str| {
        format!("module test.result_relay;\n{helper}\n@id(\"f\") fn f<T>{signature} {{ {body} }}\n@id(\"mk\") fn mk() -> Result<Bytes, Bytes> {{ let s = \"a\"; let v = string_as_str(s); Result<Bytes, Bytes>::Ok {{ value: bytes_copy(str_as_bytes(v)) }} }}\n@id(\"main\") fn main() -> i64 {{ {main} }}\n")
    };
    let error = "(r: own Result<Bytes, T>) -> Result<Bytes, T>";
    let run = "match own f<Bytes>(mk()) { Result::Ok { value } => 1, Result::Err { error } => 2, }";
    for (body, code) in [
        ("let mut k = first<T>(1); k = first<T>(2); r", "SPX-T225"),
        (
            "match own r { Result::Ok { value } => Result<Bytes, T>::Ok { value: value }, Result::Err { error } => { let mut k = error; Result<Bytes, T>::Err { error: k } }, }",
            "SPX-T226",
        ),
        (
            "let mut v = r?; let next = v; v = next; Result<Bytes, T>::Ok { value: v }",
            "SPX-T226",
        ),
    ] {
        let refused = semaprax::check(&source(error, body, "0"), "relay.spx")
            .and_then(|checked| hir::resolve(&checked))
            .unwrap_err();
        assert_eq!(refused[0].code, code, "{body}: {refused:?}");
    }
    // The payload is `Bytes` in every instance: an owner, moved like one.
    let relay = source(
        error,
        "let mut value = r?; Result<Bytes, T>::Ok { value: value }",
        run,
    );
    let resolved = hir::resolve(&program(&relay)).unwrap();
    hir::validate(&resolved).unwrap();
    let instance = &resolved.function_instances[0];
    assert_eq!(instance.type_arguments, [ResolvedType::Bytes]);
    let mut hostile = resolved.clone();
    let ResolvedStatement::Let { binding, .. } =
        &mut statements(&mut hostile.function_templates.last_mut().unwrap().body)[0]
    else {
        panic!("payload");
    };
    assert_eq!(binding.ownership, hir::OwnershipMode::Own);
    binding.ownership = hir::OwnershipMode::Value;
    assert_eq!(
        hir::validate(&hostile).unwrap_err().message,
        "generic template binding is not canonical"
    );
    // The success `T` is a local by value, and there `Bytes` is no argument.
    let success = source(
        "(r: own Result<T, Bytes>, n: i64) -> Result<T, Bytes>",
        "let mut kept = r?; let next = kept; Result<T, Bytes>::Ok { value: next }",
        "0",
    );
    let resolved = hir::resolve(&program(&success)).unwrap();
    hir::validate(&resolved).unwrap();
    let bytes = success.replace("{ 0 }", "{ match own f<Bytes>(mk(), 1) { Result::Ok { value } => 1, Result::Err { error } => 2, } }");
    let refused = semaprax::check(&bytes, "relay.spx").unwrap_err();
    assert_eq!(refused[0].code, "SPX-T225", "{refused:?}");
}
