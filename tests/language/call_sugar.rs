//! `match` over text, `|x| value` arguments, bare `self`, and `pub`.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SUGAR: &str = r#"module test.call_sugar;

@id("color.code")
pub fn code(name: string, extra: bool) -> i64
{
    match name {
        "red" | "crimson" => 1,
        "green" if extra => 2,
        "green" => 3,
        _ => 0,
    }
}

@id("shout")
fn shout(name: string) -> i64
{
    match string_concat(name, "!") { "red!" => 10, _ => 20, }
}

@id("early")
fn early(name: string) -> i64
{
    match name { "a" => { return 5; }, _ => { return 6; }, }
}

@id("apply")
fn apply(f: fn(i64) -> i64, n: i64) -> i64
{
    f(n)
}

@id("combine")
fn combine(a: i64, f: fn(i64, i64) -> i64) -> i64
{
    f(a, 1)
}

@id("counter")
pub class Counter {
    @id("counter.n")
    n: i64,
    @id("counter.next")
    pub fn next(self) -> i64
    {
        self.n + 1
    }
    @id("counter.plus")
    fn plus(self, amount: i64) -> i64
    {
        self.n + amount
    }
}

@id("main")
fn main() -> i64
{
    let c = Counter { n: 4 };
    let codes = code("crimson", true) + code("green", true) + code("green", false) + code("x", true);
    codes * 1000 + shout("red") + early("a") + apply(|x| x * 3, 5) + combine(2, |a, b: i64| { a - b })
        + c.next() + c.plus(3)
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("call.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

#[test]
fn sugar_has_the_same_canonical_text_and_graph() {
    let sugar = program(SUGAR);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    for explicit in [
        "name == \"red\" || name == \"crimson\"",
        "name == \"green\" && extra",
        "fn(x: i64) -> i64 {",
        "fn(a: i64, b: i64) -> i64 {",
        "fn plus(self: Counter, amount: i64) -> i64",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    assert!(!canonical.contains("pub "), "{canonical}");
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn sugar_runs_on_the_interpreter_and_native_c() {
    let run = |native| {
        let output = crate::probes::run_cli(SUGAR, "call-sugar", native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    // 6000 + 10 + 5 + 15 + 1 + 5 + 7
    assert_eq!(run(false), "6043");
    if command_available("clang") {
        assert_eq!(run(true), "6043");
    }
}

fn refusal(statements: &str) -> semaprax::diagnostic::Diagnostic {
    let source = format!(
        "module test.c;\n@id(\"f\")\nfn f(g: fn(i64) -> i64) -> i64\n{{\n    g(1)\n}}\n@id(\"main\")\nfn main() -> i64\n{{\n    let s = \"a\";\n    {statements}\n}}\n"
    );
    parse(&source, Path::new("call.spx")).expect_err(statements)
}

#[test]
fn text_matches_need_a_final_wildcard_and_distinct_literals() {
    for (statements, message) in [
        ("match s { \"a\" => 1, }", "a final `_`"),
        ("match s { \"a\" => 1, 2 => 2, _ => 0, }", "a final `_`"),
        (
            "match s { \"a\" => 1, \"a\" => 2, _ => 0, }",
            "already matched",
        ),
        ("match s { \"a\" | \"a\" => 2, _ => 0, }", "already matched"),
        (
            "match s { \"a\" => 1, _ if true => 2, _ => 0, }",
            "takes no guard",
        ),
    ] {
        let diagnostic = refusal(statements);
        assert_eq!(diagnostic.code, "SPX-P206", "{diagnostic}");
        assert!(diagnostic.message.contains(message), "{diagnostic}");
    }
}

#[test]
fn short_closures_need_a_declared_parameter() {
    let wrong = refusal("f(|a, b| a)");
    assert_eq!(wrong.code, "SPX-P106", "{wrong}");
    assert!(wrong.message.contains("1 parameter"), "{wrong}");
    for statements in ["let g = |x| x; 0", "unknown(|x| x)", "f((|x| x))"] {
        let diagnostic = refusal(statements);
        assert_eq!(diagnostic.code, "SPX-P201", "{diagnostic}");
    }
    let outside = parse(
        "module test.s;\nfn f(self) -> i64\n{\n    1\n}\n",
        Path::new("call.spx"),
    )
    .unwrap_err();
    assert_eq!(outside.code, "SPX-P106", "{outside}");
}
