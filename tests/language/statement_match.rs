//! Statement `match` (issue #3003): a `match` that begins a block item and has
//! an arm without a value, `Some(n) => { total += n; },`,
//! `Some(n) => total += n,` or `None => (),`.
//!
//! It is parse-level sugar for the discarded value `match` whose valueless
//! arms yield `0`, so the sugared corpus and its explicit spelling share one
//! canonical text, one graph, and one result on the reference interpreter,
//! native C, and Core Wasm. Exhaustiveness is the ordinary check, and a
//! `match` that is a value keeps `SPX-P203` and `SPX-P201` for such arms.

use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SUGAR: &str = r#"module test.statement_match;

@id("sm.color")
variant Color {
    @id("sm.color.red")
    Red,
    @id("sm.color.green")
    Green { @id("sm.color.green.n") n: i64 },
    @id("sm.color.blue")
    Blue { @id("sm.color.blue.a") a: i64, @id("sm.color.blue.b") b: i64 },
}

@id("sm.point")
record Point {
    @id("sm.point.x")
    x: i64,
}

@id("sm.bump")
fn bump(n: i64) -> i64
{
    n + 1
}

@id("sm.block")
fn block_arms(text: string) -> i64
{
    let mut total = 0;
    let mut bad = 0;
    match string_to_i64(text) {
        Some(n) => { total += n; },
        None => { bad += 1; },
    }
    total * 10 + bad
}

@id("sm.assign")
fn assign_arms(text: string) -> i64
{
    let mut total = 0;
    let mut bad = 0;
    match string_to_i64(text) {
        Some(n) => total += n,
        None => bad += 1,
    }
    total * 10 + bad
}

@id("sm.weigh")
fn weigh(color: Color) -> i64
{
    let mut weight = 0;
    let mut point = Point { x: 0 };
    match color {
        Color::Red {} => (),
        Color::Green { n } => point.x = n,
        Color::Blue { a, b } if a > b => { weight = a; weight -= b; },
        Color::Blue { a, b } => bump(a + b),
    }
    weight * 100 + point.x
}

@id("sm.scan")
fn scan(limit: i64) -> i64
{
    let mut i = 0;
    let mut zeros = 0;
    let mut small = 0;
    let mut seen = 0;
    while i < limit {
        i += 1;
        match i % 7 {
            0 => { zeros += 1; },
            1..=3 => small += 1,
            6 => { if i > 12 { break; } },
            _ => (),
        };
        match string_to_i64("4") {
            Some(n) => { match n { 4 => { seen += 1; }, _ => {}, } },
            None => {},
        }
    }
    zeros * 1000 + small * 100 + seen
}

@id("sm.first")
fn first(text: string) -> i64
{
    let mut misses = 0;
    match string_to_i64(text) {
        Some(n) => { return n; },
        None => { misses += 1; },
    }
    0 - misses
}

@id("app.main")
fn main() -> i64
{
    block_arms("12") + block_arms("x") + assign_arms("12") + assign_arms("x") + weigh(Color::Red {}) + weigh(Color::Green { n: 5 }) + weigh(Color::Blue { a: 9, b: 2 }) + weigh(Color::Blue { a: 1, b: 2 }) + scan(40) + first("3") + first("no")
}
"#;

/// What agents had to write before: every arm yields a value and the `match`
/// is discarded with `;`.
const EXPLICIT: &str = r#"module test.statement_match;

@id("sm.color")
variant Color {
    @id("sm.color.red")
    Red,
    @id("sm.color.green")
    Green { @id("sm.color.green.n") n: i64 },
    @id("sm.color.blue")
    Blue { @id("sm.color.blue.a") a: i64, @id("sm.color.blue.b") b: i64 },
}

@id("sm.point")
record Point {
    @id("sm.point.x")
    x: i64,
}

@id("sm.bump")
fn bump(n: i64) -> i64
{
    n + 1
}

@id("sm.block")
fn block_arms(text: string) -> i64
{
    let mut total = 0;
    let mut bad = 0;
    match string_to_i64(text) {
        Some(n) => { total += n; 0 },
        None => { bad += 1; 0 },
    };
    total * 10 + bad
}

@id("sm.assign")
fn assign_arms(text: string) -> i64
{
    let mut total = 0;
    let mut bad = 0;
    match string_to_i64(text) {
        Some(n) => { total += n; 0 },
        None => { bad += 1; 0 },
    };
    total * 10 + bad
}

@id("sm.weigh")
fn weigh(color: Color) -> i64
{
    let mut weight = 0;
    let mut point = Point { x: 0 };
    match color {
        Color::Red {} => 0,
        Color::Green { n } => { point.x = n; 0 },
        Color::Blue { a, b } if a > b => { weight = a; weight -= b; 0 },
        Color::Blue { a, b } => { bump(a + b); 0 },
    };
    weight * 100 + point.x
}

@id("sm.scan")
fn scan(limit: i64) -> i64
{
    let mut i = 0;
    let mut zeros = 0;
    let mut small = 0;
    let mut seen = 0;
    while i < limit {
        i += 1;
        match i % 7 {
            0 => { zeros += 1; 0 },
            1..=3 => { small += 1; 0 },
            6 => { if i > 12 { break; } 0 },
            _ => 0,
        };
        match string_to_i64("4") {
            Some(n) => { match n { 4 => { seen += 1; 0 }, _ => { 0 }, }; 0 },
            None => { 0 },
        };
    }
    zeros * 1000 + small * 100 + seen
}

@id("sm.first")
fn first(text: string) -> i64
{
    let mut misses = 0;
    match string_to_i64(text) {
        Some(n) => { return n; },
        None => { misses += 1; 0 },
    };
    0 - misses
}

@id("app.main")
fn main() -> i64
{
    block_arms("12") + block_arms("x") + assign_arms("12") + assign_arms("x") + weigh(Color::Red {}) + weigh(Color::Green { n: 5 }) + weigh(Color::Blue { a: 9, b: 2 }) + weigh(Color::Blue { a: 1, b: 2 }) + scan(40) + first("3") + first("no")
}
"#;

fn checked(source: &str, name: &str) -> semaprax::ast::Program {
    let program = parse(source, Path::new(name)).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{name}: {diagnostics:?}");
    program
}

#[test]
fn statement_match_formats_to_the_explicit_value_match_and_shares_its_graph() {
    let sugar = checked(SUGAR, "statement-match.spx");
    let explicit = checked(EXPLICIT, "statement-match-explicit.spx");
    let canonical = format::canonical(&sugar);
    assert_eq!(canonical, format::canonical(&explicit));
    let reparsed = parse(&canonical, Path::new("statement-match-canonical.spx")).unwrap();
    // Formatting twice is stable.
    assert_eq!(canonical, format::canonical(&reparsed));
    assert_eq!(graph::revision(&sugar), graph::revision(&reparsed));
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    for explicit_form in [
        "Option::Some { value: n } => { total = total + n; 0 }, Option::None {} => { bad = bad + 1; 0 }, };",
        "Color::Red {} => 0, Color::Green { n } => { point.x = n; 0 },",
        "=> { bump(a + b); 0 }, };",
        "=> { return n; }, Option::None {} => { misses = misses + 1; 0 }, };",
    ] {
        assert!(canonical.contains(explicit_form), "{explicit_form}\n{canonical}");
    }
    assert!(!canonical.contains("=> ()"), "{canonical}");
}

#[test]
fn statement_match_agrees_on_every_engine() {
    // The match helpers take owned strings, so use the text-capable
    // interpreter and web runtime for both spellings.
    for source in [SUGAR, EXPLICIT] {
        for native in [false, true] {
            if native && !crate::backend_tools::command_available("clang") {
                continue;
            }
            let run = super::probes::run_cli(source, "statement-match", native);
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
            assert_eq!(String::from_utf8(run.stdout).unwrap().trim(), "2561");
        }
        if crate::backend_tools::command_available("node") {
            super::wasm_map_collections_v2::run_with(
                source,
                "if (instance.exports.semaprax_main() !== 2561n) throw Error('statement match');",
                1,
                16,
            );
        }
    }
}

fn body(body: &str) -> String {
    format!(
        "module test.statement_match;\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let o = string_to_i64(\"1\");\n    let mut total = 0;\n    {body}\n}}\n"
    )
}

#[test]
fn statement_match_keeps_exhaustiveness() {
    let source = body("match o { Some(n) => { total += n; }, } total");
    let program = parse(&source, Path::new("missing-arm.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(
        diagnostics.iter().any(|item| item.code == "SPX-M101"),
        "{diagnostics:?}"
    );
}

#[test]
fn a_match_that_is_a_value_keeps_its_refusals() {
    for (name, text, code, help) in [
        (
            "bound block arm",
            "let v = match o { Some(n) => { total += n; }, None => 0, }; v + total",
            "SPX-P203",
            None,
        ),
        (
            "bound assignment arm",
            "let v = match o { Some(n) => total += n, None => 0, }; v + total",
            "SPX-P201",
            None,
        ),
        (
            "final item of a body that needs a value",
            "match o { Some(n) => { total += n; }, None => {}, }",
            "SPX-P203",
            Some("is a statement"),
        ),
        (
            "operand",
            "match o { Some(n) => { total += n; }, None => {}, } + total",
            "SPX-P203",
            Some("is a statement"),
        ),
    ] {
        let refusal = parse(&body(text), Path::new("refused.spx")).expect_err(name);
        assert_eq!(refusal.code, code, "{name}: {refusal:?}");
        if let Some(help) = help {
            let given = refusal.help.as_deref().unwrap_or_default();
            assert!(given.contains(help), "{name}: {given}");
        }
    }
}

/// A `match` whose arms all end with a value is a statement when another item
/// follows its `}`, and a block arm may leave out its `,`.
#[test]
fn a_value_match_before_another_item_and_block_arms_without_commas() {
    let sugar = body(
        "match o { Some(n) => string_len(\"ab\"), None => string_len(\"c\"), }\n    \
         match o {\n        Some(n) => { total += n; }\n        None => { total = 1; }\n    }\n    \
         let v = match o { Some(n) => { n } None => { 0 } };\n    v + total",
    );
    let explicit = body(
        "match o { Some(n) => string_len(\"ab\"), None => string_len(\"c\"), };\n    \
         match o { Some(n) => { total += n; 0 }, None => { total = 1; 0 }, };\n    \
         let v = match o { Some(n) => { n }, None => { 0 }, };\n    v + total",
    );
    let short = parse(&sugar, Path::new("follows.spx")).unwrap();
    let long = parse(&explicit, Path::new("follows.spx")).unwrap();
    assert_eq!(format::canonical(&short), format::canonical(&long));
    assert_eq!(graph::revision(&short), graph::revision(&long));
    // An arm that is no block keeps its `,`, and an operator still continues
    // a block arm.
    let text = body("let v = match o { Some(n) => n None => 0, };\n    v");
    let refusal = parse(&text, Path::new("refused.spx")).expect_err(&text);
    assert_eq!(refusal.code, "SPX-P106", "{refusal:?}");
    assert!(
        refusal.message.contains("`,` after match arm"),
        "{refusal:?}"
    );
    let continued = body("let v = match o { Some(n) => { n } + 1, None => 0, };\n    v");
    parse(&continued, Path::new("continued.spx")).unwrap();
}

/// Issue #3018: a value arm before a block arm whose last item is a statement
/// `if`, and a `match` on string literals, which is an `if` chain.
const LATER: &str = r#"module test.statement_match_later;

@id("app.main")
fn main() -> i64
{
    let o = string_to_i64("1");
    let mut total = 0;
    match o { Some(n) => string_len("ab"), None => { if total == 0 { total += 1; } }, }
    let name = "b";
    match name { "a" => { total += 10; }, "b" | "c" => total += 20, _ => (), }
    total
}
"#;

const LATER_EXPLICIT: &str = r#"module test.statement_match_later;

@id("app.main")
fn main() -> i64
{
    let o = string_to_i64("1");
    let mut total = 0;
    match o { Some(n) => { string_len("ab"); 0 }, None => { if total == 0 { total += 1; } 0 }, };
    let name = "b";
    match name { "a" => { total += 10; 0 }, "b" | "c" => { total += 20; 0 }, _ => 0, };
    total
}
"#;

#[test]
fn statement_match_settles_later_valueless_arms_and_string_literals() {
    let sugar = checked(LATER, "statement-match-later.spx");
    let explicit = checked(LATER_EXPLICIT, "statement-match-later-explicit.spx");
    let canonical = format::canonical(&sugar);
    assert_eq!(canonical, format::canonical(&explicit));
    let reparsed = parse(&canonical, Path::new("statement-match-later-canonical.spx")).unwrap();
    assert_eq!(canonical, format::canonical(&reparsed));
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    assert!(
        canonical.contains("Option::Some { value: n } => { string_len(\"ab\"); 0 },"),
        "{canonical}"
    );
    assert!(
        canonical.contains("if name == \"a\" { total = total + 10; 0 }"),
        "{canonical}"
    );
    super::copy_try_engines::interpreter_and_native_return(LATER, "later arms", 20);
    if crate::backend_tools::command_available("node") {
        let bytes = semaprax::wasm::emit_module(&sugar).unwrap();
        assert_eq!(bytes, semaprax::wasm::emit_module(&sugar).unwrap());
        let dir = crate::temp_dir::TempDir::new("statement-match-text");
        let path = dir.join("later.wasm");
        std::fs::write(&path, bytes).unwrap();
        crate::probes::assert_scalar_view(&path, "0", "20", "ok", "later arms");
    }
}

/// A `match` item in which every arm has a value, written without its `;`
/// before the next block item, is the discarded `match` that canonical text
/// prints with the `;`. A `match` that ends the block stays its value.
#[test]
fn a_value_match_before_the_next_item_is_discarded() {
    let source = |end: &str| {
        format!(
            "module test.items;\n\n@id(\"items.count\")\nfn count(o: Option<i64>, n: i64) -> i64\n{{\n    let mut total = n;\n    match o {{ Some(v) => v, None => 0, }}{end}\n    total += 1;\n    match o {{ Some(v) => v + total, None => total, }}\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let o: Option<i64> = Some(4);\n    count(o, 1)\n}}\n"
        )
    };
    let written = parse(&source(""), Path::new("items.spx")).unwrap();
    let explicit = parse(&source(";"), Path::new("items.spx")).unwrap();
    assert!(verify::verify(&written).is_empty());
    let canonical = format::canonical(&written);
    assert_eq!(canonical, format::canonical(&explicit));
    assert!(
        canonical.contains("Option::None {} => 0, };\n"),
        "{canonical}"
    );
}
