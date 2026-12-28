use super::web_command_input::Program;
use semaprax::{codegen, format, graph, hir, interpreter, parse, verify};
use std::process::Command;
const SOURCE: &str = r#"module ordering;
@id("ordering.main") fn main()->i64 {
 let a="a";let b="ab";let nul="a\u{0}b";let longer="a\u{0}c";let bmp="\u{e000}";let supplementary="\u{10000}";
 if a<b && a<=a && b>a && b>=b && nul<longer && bmp<supplementary && !(b<a) {42} else {1}
}
"#;
#[test]
fn utf8_ordering_handles_prefix_nul_and_supplementary_scalars() {
    let ast = parse(SOURCE, "ordering.spx").unwrap();
    assert!(verify::verify(&ast).is_empty());
    let canonical = format::canonical(&ast);
    let round = parse(&canonical, "ordering.spx").unwrap();
    assert_eq!(canonical, format::canonical(&round));
    hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
    graph::verify_json(&ast, &graph::to_json(&ast).unwrap()).unwrap();
    let dir = crate::temp_dir::TempDir::new("string-ordering");
    let path = dir.join("ordering.spx");
    std::fs::write(&path, SOURCE).unwrap();
    let result = interpreter::interpret(
        &path,
        "ordering.main",
        &[],
        &interpreter::InterpreterOptions::default(),
    )
    .unwrap();
    assert!(
        result.envelope.contains("\"value\":\"42\""),
        "{}",
        result.envelope
    );
    let c = dir.join("ordering.c");
    std::fs::write(&c, codegen::emit_c(&ast).unwrap()).unwrap();
    for optimization in ["-O0", "-O2"] {
        let binary = dir.join(format!("ordering{optimization}"));
        let output = Command::new("clang")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", optimization])
            .arg(&c)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(binary).output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
    }
    dir.close().unwrap();
}
#[test]
fn string_ordering_requires_matching_operand_types_and_keeps_arithmetic_closed() {
    for (expression, code) in [
        ("\"a\"<1", "SPX-T208"),
        ("\"a\"-\"b\"", "SPX-T250"),
        ("\"a\"+1", "SPX-T250"),
    ] {
        let source = format!("module negative; fn main()->i64 {{ let ignored={expression};0 }}");
        let program = parse(&source, "ordering-negative.spx").unwrap();
        let diagnostics = verify::verify(&program);
        assert!(
            diagnostics.iter().any(|e| e.code == code),
            "{diagnostics:?}"
        );
    }
}

/// A `string` and a `str` in any mix: names of a node, items of a loop,
/// parameters, fields and literals.
const MIXED: &str = r#"module cli.probe;

permit { process.stdout.write }

record Person { name: string }

variant Tree { Leaf, Node { left: Tree, key: string, right: Tree } }

fn insert(tree: Tree, key: string) -> Tree {
    match tree {
        Tree::Leaf => Tree::Node { left: Tree::Leaf, key: key, right: Tree::Leaf },
        Tree::Node { left, key: here, right } => if key < here {
            Tree::Node { left: insert(left, key), key: here, right: right }
        } else if here < key {
            Tree::Node { left: left, key: here, right: insert(right, key) }
        } else {
            tree
        },
    }
}

fn show(tree: Tree) -> string {
    match tree {
        Tree::Leaf => "",
        Tree::Node { left, key, right } => show(left) + key + " " + show(right),
    }
}

fn smallest(names: borrow Vec<string>, limit: borrow str) -> string {
    let mut best = "~";
    for name in names {
        if name < best && name >= limit { best = name; }
    }
    best
}

fn signs(a: borrow str, b: string) -> string {
    let mut out = "";
    if a < b { out += "<"; }
    if a <= b { out += "("; }
    if b > a { out += ">"; }
    if b >= a { out += ")"; }
    out + "|"
}

fn main() -> i64 uses { process.stdout.write } {
    let mut tree = Tree::Leaf;
    for word in ["pear", "fig", "apple", "plum", "fig"] { tree = insert(tree, word); }
    println(show(tree));
    let names = ["mo", "ann", "bob"];
    println("{} {}", smallest(names, "b"), smallest(names, ""));
    let person = Person { name: "bo" };
    for name in names {
        if person.name > name { println(name); }
        if name <= person.name { println("not after"); }
    }
    if names[0] < names[1] { println("wrong"); }
    if names[1] < "b" { println("early"); }
    print(signs("a", "ab"));
    print(signs("b", "a"));
    print(signs("é", "é"));
    print(signs("\u{e000}", "\u{10000}"));
    print(signs("a\u{0}b", "a\u{0}c"));
    println(signs("abcdefgh1", "abcdefgh0"));
    0
}
"#;

#[test]
fn texts_and_views_order_in_place_on_every_engine() {
    let canonical = format::canonical(&parse(MIXED, "mixed.spx").unwrap());
    for compared in [
        "name < string_as_str(best)",
        "a < string_as_str(b)",
        "string_as_str(person.name) > name",
        "< str\"b\"",
    ] {
        assert!(canonical.contains(compared), "{compared}: {canonical}");
    }
    let expected = "apple fig pear plum \nbob ann\nann\nnot after\nearly\n\
                    <(>)||()|<(>)|<(>)||\n";
    Program::new(MIXED).gives(&[], b"", (0, "", expected));
}

/// The comparison only reads the text whose view is in use.
#[test]
fn a_text_with_a_live_view_may_be_ordered() {
    let source = "module live;\n@id(\"f\") fn f(s: string, t: string) -> i64 { let v = string_as_str(s); let n = if s < t { 1 } else { 0 }; n + str_len_bytes(v) }\n@id(\"app.main\") fn main() -> i64 { f(\"a\", \"b\") }\n";
    let program = parse(source, "live.spx").unwrap();
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
    codegen::emit_c(&program).unwrap();
}

#[test]
fn a_mix_that_nothing_lends_says_what_to_write() {
    let source = "module negative;\nfn f(a: borrow str, b: string) -> bool { a < b + \"x\" }\nfn main() -> i64 { 0 }\n";
    let found = verify::verify(&parse(source, "negative.spx").unwrap());
    let refusal = found.iter().find(|item| item.code == "SPX-T208").unwrap();
    let help = refusal.help.as_deref().unwrap_or_default();
    assert!(help.contains("`string_as_str(name)`"), "{refusal:?}");
}
