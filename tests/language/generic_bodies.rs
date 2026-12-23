//! Local updates and loops in the body of a generic function, and the located
//! refusal of the statements that such a body does not admit (#2986).
use super::owned_text_loop_exits::{
    assert_interpreter, assert_native_settlement, assert_roundtrip, program,
};
use super::payload_free_variants::run_wasm;
use semaprax::hir::{self, ResolvedExprKind, ResolvedStatement};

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

/// Texts and owned elements. Core Wasm admits no generic instances in its text
/// profile, so these run on the interpreter and native C.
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

@id("run.text") fn run_text() -> i64 { text<i64>(1, 4) }
@id("run.text-failure") fn run_text_failure() -> i64 { text<bool>(true, 2) }
@id("run.items") fn run_items() -> i64 { items<char>(vec_with_capacity<char>(3usize), 'a', 3) }
@id("run.items-failure") fn run_items_failure() -> i64 { items<u8>(vec_with_capacity<u8>(1usize), 1u8, 3) }
"#;

fn source() -> String {
    [SCALARS, OWNED].concat()
}

const CASES: &[(&str, &str, bool)] = &[
    ("run.last", "ok|7", false),
    ("run.first", "ok|4", false),
    ("run.sum", "ok|1000", false),
    ("run.scalars", "ok|10", false),
    ("run.text", "ok|36", false),
    ("run.text-failure", "semaprax.arithmetic.v1|4", false),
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

#[test]
fn generic_bodies_native_settlement() {
    assert_native_settlement(&source(), CASES);
}

#[test]
fn generic_bodies_core_wasm() {
    if let Some(result) = run_wasm(SCALARS, "generic-bodies") {
        assert_eq!(result.trim().trim_end_matches('n'), "74100010");
    }
}

/// The first statement or value that a generic body does not admit, and the
/// text of the source at the reported position.
fn refusal(declarations: &str, body: &str) -> (String, String) {
    let source = format!(
        "module test.generic_refusal;\n{declarations}\n@id(\"f\") fn f<T>(x: T, n: i64) -> i64 {{ {body} }}\n@id(\"main\") fn main() -> i64 {{ f<i64>(1, 4) }}\n"
    );
    let mut errors = semaprax::check(&source, "refusal.spx")
        .and_then(|checked| hir::resolve(&checked))
        .unwrap_err();
    let error = errors.remove(0);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(error.code, "SPX-T226", "{body}: {error:?}");
    assert_eq!(error.path.as_deref(), Some("refusal.spx"));
    assert!(error.message.contains("generic function `f`"), "{error:?}");
    let help = error.help.as_deref().unwrap();
    assert!(help.contains("function without type parameters"), "{help}");
    let span = error.span.unwrap();
    (
        source[span.start..span.end].to_owned(),
        error.message.to_string(),
    )
}

#[test]
fn other_statements_of_a_generic_body_are_refused_where_they_stand() {
    let record = "@id(\"p\") record P { @id(\"p.b\") b: i64 }";
    for (declarations, body, at) in [
        (
            "",
            "let mut i = 0; while true { i += 1; if i > n { break; } } i",
            "break",
        ),
        (
            "",
            "let mut i = 0; while i < n { i += 1; if i == 2 { continue; } } i",
            "continue",
        ),
        ("", "let a = [1u8; 4]; n", "[1u8; 4]"),
        (record, "let mut p = P { b: 1 }; p.b = 3; n", "P { b: 1 }"),
        (
            "",
            "let k = n; let mut v = vec_with_capacity<i64>(4usize); k",
            "let mut v = vec_with_capacity<i64>(4usize);",
        ),
    ] {
        let (found, message) = refusal(declarations, body);
        assert_eq!(
            found.trim_end_matches(';'),
            at.trim_end_matches(';'),
            "{message}"
        );
    }
}

/// The update that source checks admit is still proved for the template itself
/// and for each admitted type argument.
#[test]
fn a_forged_update_of_a_generic_body_is_refused() {
    let resolved = hir::resolve(&program(&source())).unwrap();
    hir::validate(&resolved).unwrap();
    let forge = |change: &dyn Fn(&mut ResolvedStatement)| {
        let mut hostile = resolved.clone();
        let template = hostile
            .function_templates
            .iter_mut()
            .find(|template| template.id.as_str() == "body.last")
            .unwrap();
        let ResolvedExprKind::Block { statements, .. } = &mut template.body.kind else {
            panic!("block body");
        };
        change(&mut statements[0]);
        assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
    };
    // The target of the update in the loop is no longer mutable.
    forge(&|statement| {
        let ResolvedStatement::Let { mutable, .. } = statement else {
            panic!("binding");
        };
        *mutable = false;
    });
    // The target has another type than the value.
    forge(&|statement| {
        let ResolvedStatement::Let { binding, .. } = statement else {
            panic!("binding");
        };
        binding.ty = hir::ResolvedType::I64;
    });
}
