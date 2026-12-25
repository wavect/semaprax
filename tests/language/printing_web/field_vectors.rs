//! A vector in a field of a record where a name could stand, on the
//! interpreter, native C11 and the default web package, and the form that each
//! refusal of such a field names.

use super::{command_available, engines, main_calls, main_with, run};
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, hir, parse, verify};
use std::path::Path;

const TEAM: &str = r#"@id("p") record Player { @id("p.name") name: string, @id("p.age") age: i64 }
@id("t") record Team {
    @id("t.name") name: string,
    @id("t.scores") scores: Vec<i64>,
    @id("t.names") names: Vec<string>,
}
@id("c") record Club { @id("c.team") team: Team, @id("c.players") players: Vec<Player> }
@id("first") fn first(v: borrow Vec<i64>) -> i64 { v[0] }
@id("each") fn each(items: borrow Vec<Player>) uses { process.stdout.write }
{
    for item in items { println("{} {}", item.name, item.age); }
}
"#;

const MADE: &str =
    "    let t = Team { name: \"red\", scores: [3, 1, 2], names: [\"x\", \"y\"] };\n";

fn source(body: &str) -> String {
    main_with("process.stdout.write", TEAM, body)
}

fn everywhere(body: &str, stdout: &str) {
    let source = source(body);
    let program = parse(&source, Path::new("fields.spx")).unwrap_or_else(|error| panic!("{error}"));
    let canonical = format::canonical(&program);
    let again =
        parse(&canonical, Path::new("fields.spx")).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(format::canonical(&again), canonical);
    for source in [source.as_str(), canonical.as_str()] {
        for native in engines() {
            assert_eq!(
                run(source, native),
                (Some(0), format!("{stdout}0\n"), String::new()),
                "native={native}\n{source}"
            );
        }
    }
    if command_available("node") {
        for outcome in main_calls(&source) {
            assert_eq!(outcome["value"], "0", "{outcome}\n{source}");
            assert_eq!(outcome["stdout"], stdout, "{source}");
        }
    }
}

fn refusals(source: &str) -> Vec<Diagnostic> {
    let program = parse(source, Path::new("fields.spx")).unwrap_or_else(|error| panic!("{error}"));
    let found = verify::verify(&program);
    found
        .into_iter()
        .filter(|row| row.severity.is_error())
        .collect()
}

/// The first refusal with `code` names `form`.
fn names(source: &str, code: &str, form: &str) {
    let found = refusals(source);
    let row = (found.iter())
        .find(|row| row.code == code)
        .unwrap_or_else(|| panic!("{code}: {found:?}\n{source}"));
    let help = row.help.as_deref().unwrap_or_default();
    assert!(help.contains(form), "{help}\n{source}");
}

#[test]
fn an_empty_list_takes_the_type_of_its_field() {
    everywhere(
        "    let t = Team { name: \"a\", scores: [], names: [] };\n    println(\"{} {}\", t.scores.len(), t.names.is_empty());\n    let many = false;\n    let u = Team { name: \"b\", scores: if many { [1, 2] } else { [] }, names: [\"x\"] };\n    println(\"{} {}\", u.scores.is_empty(), u.names.len());\n    0",
        "0 true\ntrue 1\n",
    );
    // An empty list where no field declares a vector stays a byte array.
    assert!(!refusals(&source(
        "    let p = Player { name: \"a\", age: [] };\n    0"
    ))
    .is_empty());
}

#[test]
fn a_field_has_the_reading_methods_of_a_vector() {
    everywhere(
        &format!("{MADE}    println(\"{{}} {{}}\", t.scores.len(), t.names.join(\", \"));\n    let c = Club {{ team: t, players: [] }};\n    for i in 0..2 {{ println(c.team.names.join(\"+\")); }}\n    if c.team.scores.len() == 3usize && c.players.is_empty() {{ println(\"yes\"); }}\n    0"),
        "3 x, y\nx+y\nx+y\nyes\n",
    );
    // A text has no `len`, and numbers have no `join`.
    for (call, code) in [
        ("t.name.len()", "SPX-T203"),
        ("t.scores.join(\",\")", "SPX-T203"),
    ] {
        let found = refusals(&source(&format!("{MADE}    let x = {call};\n    0")));
        assert!(
            found.iter().any(|row| row.code == code),
            "{call}: {found:?}"
        );
    }
}

#[test]
fn a_loop_reads_the_vector_in_a_field() {
    for (header, line, stdout) in [
        ("x in t.scores", "println(\"{x}\");", "3\n1\n2\n"),
        ("x in t.scores.iter()", "println(\"{x}\");", "3\n1\n2\n"),
        ("x in t.scores.rev()", "println(\"{x}\");", "2\n1\n3\n"),
        (
            "(i, x) in t.scores.enumerate()",
            "println(\"{i} {x}\");",
            "0 3\n1 1\n2 2\n",
        ),
        (
            "x in t.scores",
            "if x == 1 { continue; } println(\"{x}\");",
            "3\n2\n",
        ),
        ("n in t.names", "println(n);", "x\ny\n"),
        (
            "n in t.names",
            "if n == \"x\" { continue; } println(n); break;",
            "y\n",
        ),
        (
            "(i, n) in t.names.enumerate()",
            "println(\"{i}{n}\");",
            "0x\n1y\n",
        ),
        ("_ in t.names", "println(\"-\");", "-\n-\n"),
    ] {
        everywhere(
            &format!("{MADE}    for {header} {{ {line} }}\n    0"),
            stdout,
        );
    }
    // The field of a field, inside another loop.
    everywhere(
        &format!("{MADE}    let c = Club {{ team: t, players: [] }};\n    for i in 0..2 {{ for x in c.team.scores {{ println(\"{{i}} {{x}}\"); }} }}\n    0"),
        "0 3\n0 1\n0 2\n1 3\n1 1\n1 2\n",
    );
}

#[test]
fn each_refusal_names_a_form_that_runs() {
    let code = |body: &str| source(&format!("{MADE}    {body}\n    0"));
    let sorted = "let next = Team { name: t.name, scores: items, names: t.names };";
    names(&code("t.scores.sort();"), "SPX-T203", sorted);
    names(
        &code("t.scores.push(4);"),
        "SPX-T203",
        "let mut items: Vec<i64> = t.scores;",
    );
    names(
        &code("let u = t with { scores: [1] };"),
        "SPX-T268",
        "let next = Team { name: t.name, scores: …, names: t.names };",
    );
    names(
        &source("    let mut t = Team { name: \"a\", scores: [], names: [] };\n    t.scores = [1];\n    0"),
        "SPX-U109",
        "let next = Team { name: t.name, scores: …, names: t.names };",
    );
    names(
        &code("let c = Club { team: t, players: [Player { name: \"a\", age: 1 }] };\n    for p in c.players { println(p.name); }"),
        "SPX-T284",
        "`each(c.players)`",
    );
    everywhere(
        &format!("{MADE}    let mut items: Vec<i64> = t.scores;\n    items.sort();\n    {sorted}\n    println(\"{{}} {{}}\", next.scores[0], next.names[1]);\n    let c = Club {{ team: next, players: [Player {{ name: \"a\", age: 1 }}] }};\n    each(c.players);\n    for i in 0..c.players.len() {{ println(\"{{}}\", c.players[i].name); }}\n    0"),
        "1 y\na 1\na\n",
    );
}

/// The replay of the loop refused these as `SPX-H006`, after the verifier had
/// accepted them.
#[test]
fn a_field_lent_in_a_loop_is_an_ordinary_refusal() {
    for body in [
        "for i in 0..2 { println(\"{}\", first(t.scores)); }",
        "let mut i = 0; while i < first(t.scores) { i += 1; }",
        "for n in \"ab\" { println(\"{}\", first(t.scores)); }",
    ] {
        let source = source(&format!("{MADE}    {body}\n    0"));
        let found = refusals(&source);
        assert_eq!(found.len(), 1, "{found:?}\n{source}");
        assert_eq!(found[0].code, "SPX-T252", "{found:?}");
        assert!(found[0]
            .help
            .as_deref()
            .unwrap()
            .contains("let items: Vec<i64> = t.scores;"));
    }
    everywhere(
        &format!("{MADE}    let once = first(t.scores);\n    let items: Vec<i64> = t.scores;\n    for i in 0..2 {{ println(\"{{}}\", once + first(items)); }}\n    0"),
        "6\n6\n",
    );
    // A vector of texts or rows is lent in a loop, and any field outside one.
    let lent = source(&format!(
        "{MADE}    println(\"{{}}\", first(t.scores));\n    0"
    ));
    assert!(refusals(&lent).is_empty());
    assert!(hir::resolve(&parse(&lent, Path::new("fields.spx")).unwrap()).is_ok());
}

#[test]
fn a_missing_identity_is_named() {
    for (field, ty, list) in [("v", "Vec<i64>", "[1]"), ("w", "Vec<string>", "[\"a\"]")] {
        let source = main_with(
            "process.stdout.write",
            &format!("@id(\"app.r\") record R {{ n: string, {field}: {ty} }}\n"),
            &format!("    let r = R {{ n: \"a\", {field}: {list} }};\n    println(r.n);\n    0"),
        );
        let found = refusals(&source);
        assert!(found.iter().all(|row| row.code != "SPX-T309"), "{found:?}");
        let form = format!(
            "record R {{ @id(\"app.r.n\") n: string, @id(\"app.r.{field}\") {field}: {ty} }}"
        );
        assert!(
            found
                .iter()
                .any(|row| row.help.as_deref().is_some_and(|help| help.contains(&form))),
            "{found:?}"
        );
    }
}

/// No line of these files has a template, a method or an index that would ask
/// for a provided function by name: the loop and the `==` alone do.
#[test]
fn a_form_brings_its_function_without_other_words() {
    everywhere(
        &format!("{MADE}    for name in t.names {{ println(name); }}\n"),
        "x\ny\n",
    );
    let equal = "module m;\n\n@id(\"m.main\")\nfn main() -> i64 {\n    let a = [1, 2];\n    \
                 let b = [1, 2];\n    if a == b { 1 } else { 0 }\n}\n";
    for native in engines() {
        assert_eq!(run(equal, native).1, "1\n", "native={native}");
    }
}
