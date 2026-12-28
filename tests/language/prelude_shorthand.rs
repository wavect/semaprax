//! `Some(x)`, `None`, `Ok(v)`, `Err(e)` and constructors without type
//! arguments, resolved only from declared result and binding types.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SHORT: &str = r#"module test.prelude_shorthand;

@id("short.half")
fn half(value: i64) -> Option<i64>
{
    if value < 0 {
        return None;
    }
    if value % 2 == 0 { Some(value / 2) } else { Option::None {} }
}

@id("short.divide")
fn divide(left: i64, right: i64) -> Result<i64, i64>
{
    match right { 0 => Err(7), _ => Result::Ok(left / right), }
}

@id("main")
fn main() -> i64
{
    let known: Option<i64> = Some(3);
    let empty: Option<i64> = Option::None {};
    let a = match known { Some(v) => v, None => 100, };
    let b = match empty { None => 10, Option::Some(v) => v, };
    let c = match half(8) { Some(v) => v, None => 0, };
    let d = match half(-8) { Some(v) => v, None => 1, };
    let e = match divide(9, 3) { Ok(v) => v, Err(code) => code, };
    let f = match divide(9, 0) { Ok(v) => v, Err(code) => code, };
    a + b + c + d + e + f
}
"#;

const RESULT: &str = "28";

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("short.spx")).unwrap()
}

fn run(source: &str, native: bool) -> String {
    let output = crate::probes::run_cli(source, "prelude-shorthand", native);
    assert!(
        output.status.success(),
        "native={native}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn short_constructors_normalize_to_the_explicit_form() {
    let short = program(SHORT);
    let errors = verify::verify(&short);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&short);
    for explicit in [
        "Option<i64>::Some { value: value / 2 }",
        "Option<i64>::None {}",
        "Result<i64, i64>::Err { error: 7 }",
        "Result<i64, i64>::Ok { value: left / right }",
        "let known: Option<i64> = Option<i64>::Some { value: 3 };",
        "Option::Some { value: v }",
        "Result::Err { error: code }",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn short_constructors_run_on_the_interpreter_and_native_c() {
    assert_eq!(run(SHORT, false), RESULT);
    if command_available("clang") {
        assert_eq!(run(SHORT, true), RESULT);
    }
}

/// A parameter, a field and the variable of an assignment declare the type too.
const DECLARED: &str = r#"module test.prelude_places;

@id("user") record User { @id("user.age") age: i64, @id("user.nick") nick: Option<i64>, }
@id("or") fn or(o: Option<i64>, other: i64) -> i64 { match o { Some(n) => n, None => other, } }
@id("size") fn size(r: own Result<string, i64>) -> i64
{
    match r { Ok(text) => string_len(text), Err(code) => code, }
}
@id("of") fn of(user: User) -> i64 { or(user.nick, 0) + user.age }

@id("main")
fn main() -> i64
{
    let user = User { age: 3, nick: Some(40) };
    let other = User { age: 5, nick: None };
    let mut best: Option<i64> = None;
    if user.age < other.age { best = Some(600); }
    of(user) + of(other) + or(best, 1) + or(None, 1000) + or(if other.age > 9 { None } else { Some(7000) }, 1)
        + size(Ok("ab")) * 10000 + size(Err(3)) * 100000
}
"#;

#[test]
fn declared_places_type_the_short_constructors() {
    let short = program(DECLARED);
    let errors = verify::verify(&short);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&short);
    for explicit in [
        "nick: Option<i64>::Some { value: 40 }",
        "nick: Option<i64>::None {}",
        "best = Option<i64>::Some { value: 600 };",
        "or(Option<i64>::None {}, 1000)",
        "size(Result<string, i64>::Err { error: 3 })",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    assert_eq!(format::canonical(&program(&canonical)), canonical);
    assert_eq!(run(DECLARED, false), "328648");
    if command_available("clang") {
        assert_eq!(run(DECLARED, true), "328648");
    }
}

/// A file's own declaration always wins over the prelude meaning.
#[test]
fn own_declarations_keep_their_names() {
    let function = r#"module t;

@id("t.some")
fn Some(value: i64) -> Option<i64>
{
    Option<i64>::Some { value: value + 40 }
}

@id("t.wrap")
fn wrap() -> Option<i64>
{
    Some(2)
}

@id("main")
fn main() -> i64
{
    match wrap() { Option::Some { value: v } => v, Option::None {} => 0, }
}
"#;
    assert_eq!(run(function, false), "42");
    let binding =
        "module t;\n\n@id(\"main\")\nfn main() -> i64\n{\n    match 5 { None => None + 1, }\n}\n";
    assert_eq!(run(binding, false), "6");
}

#[test]
fn an_undeclared_type_is_still_required() {
    // Nothing declares the type of `loose`, so it is not guessed.
    for (body, code) in [
        ("let loose = Option::Some(1);\n    0", "SPX-T221"),
        ("let loose = Some(1);\n    0", "SPX-T203"),
    ] {
        let source = format!("module t;\n@id(\"main\")\nfn main() -> i64\n{{\n    {body}\n}}\n");
        let errors = verify::verify(&program(&source));
        assert!(
            errors.iter().any(|error| error.code == code),
            "{code}: {errors:?}"
        );
    }
}
