//! Tuples of scalars and strings (#2887): parse-level spelling of records
//! named after their element types.

use super::copy_try_engines::engines_return;
use crate::backend_tools::command_available;
use crate::probes::{native_cli, run_cli};
use semaprax::ast::Program;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const COPY: &str = r#"module test.tuples;

@id("tup.pair")
fn pair() -> (i64, i64)
{
    (1, 2)
}

@id("tup.sort")
fn sort(a: i64, b: i64) -> (i64, i64)
{
    if a <= b {
        return (a, b);
    }
    (b, a)
}

@id("tup.wide")
fn wide(n: i64) -> (usize, f64, char, bool)
{
    match n { 0 => (3usize, 1.5, 'x', true), _ => (4usize, 0.5, 'y', false), }
}

@id("tup.add")
fn add(t: (i64, i64)) -> i64
{
    t.0 * 10 + t.1
}

@id("tup.fib")
fn fib(n: i64) -> i64
{
    let (mut a, mut b) = (0, 1);
    for i in 0..n {
        (a, b) = (b, a + b);
    }
    a
}

@id("tup.gcd")
fn gcd(x: i64, y: i64) -> i64
{
    let mut a = x;
    let mut b = y;
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

@id("tup.step")
fn step(a: i64, b: i64) -> (i64, i64)
{
    (b, a - b)
}

@id("tup.walk")
fn walk(n: i64) -> i64
{
    let (mut a, mut b) = (n, 1);
    if n > 2 {
        (a, b) = step(a, b);
    }
    (a, b) = step(a, b);
    a * 100 + b
}

@id("tup.main")
fn total() -> i64
{
    let (a, b) = pair();
    let (_, high) = sort(9, 4);
    let t = (a, b + 1);
    let mut u: (i64, i64) = (7, 8);
    u.0 = 5;
    let (count, half, letter, flag) = wide(0);
    let seen = if count == 3usize && half == 1.5 && letter == 'x' && flag { 1 } else { 0 };
    let (p, q): (i64, i64) = u;
    a + b * 10 + high * 100 + add(t) * 1000 + p * 100000 + q * 1000000 + seen * 10000000
}
"#;

const OWNED: &str = r#"module test.owned_tuples;

@id("own.split")
fn split(text: string) -> (string, i64)
{
    let size = string_len(text);
    (text + "!", size)
}

@id("own.names")
fn names() -> (string, string)
{
    ("left", "right")
}

@id("own.stored")
fn stored() -> i64
{
    let grid = vec_push<(i64, i64)>(vec_with_capacity<(i64, i64)>(2usize), (5, 8));
    let (p, q): (i64, i64) = vec_get<(i64, i64)>(grid, 0usize);
    p * 10 + q
}

@id("app.main")
fn main() -> i64
{
    let (text, size) = split("abc");
    let (_, second) = names();
    let t = split("wxyz");
    let kept = t.0;
    string_len(text) * 1000 + size * 100 + string_len(second) * 10 + string_len(kept) + stored() * 10000
}
"#;

fn program(source: &str) -> Program {
    parse(source, Path::new("tuples.spx")).unwrap()
}

fn with_main(expression: &str) -> String {
    format!("{COPY}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {expression}\n}}\n")
}

/// Canonical text after checking that it means the same program.
fn canonical(source: &str) -> String {
    let sugar = program(source);
    let errors: Vec<_> = verify::verify(&sugar)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let text = format::canonical(&sugar);
    let explicit = program(&text);
    assert_eq!(format::canonical(&explicit), text);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    text
}

#[test]
fn tuples_are_records_named_after_their_elements() {
    let text = canonical(&with_main("total()"));
    for explicit in [
        "@id(\"test.tuples.tuple_i64_i64\")\nrecord TupleI64I64 {",
        "@id(\"test.tuples.tuple_i64_i64.first\")\n    first: i64,",
        "record TupleUsizeF64CharBool {",
        "fn pair() -> TupleI64I64",
        "TupleI64I64 { first: 1, second: 2 }",
        "t.first * 10 + t.second",
        "let mut a = 0;",
    ] {
        assert!(text.contains(explicit), "{explicit}\n{text}");
    }
    assert_eq!(text.matches("record Tuple").count(), 2, "{text}");
    canonical(OWNED);
}

/// Tuple spelling added to canonical text reuses the record already there.
#[test]
fn canonical_text_still_accepts_tuple_spelling() {
    let text = format!(
        "{}\n@id(\"tup.more\")\nfn more() -> (i64, i64)\n{{\n    let (a, b) = pair();\n    (b, a)\n}}\n",
        canonical(&with_main("total()"))
    );
    assert_eq!(canonical(&text).matches("record Tuple").count(), 2);
}

#[test]
fn copy_tuples_agree_on_every_engine() {
    for (expression, expected) in [
        ("total()", 18_513_921),
        ("fib(10)", 55),
        ("gcd(48, 18)", 6),
        ("walk(5)", 397),
        ("walk(2)", 101),
        ("(1, 2).1", 2),
        ("add((4, 2))", 42),
        ("{ let mut n = 0; while (n, 9).0 < 3 { n += 1; } n }", 3),
    ] {
        engines_return(&with_main(expression), expression, expected);
    }
}

#[test]
fn owned_strings_move_out_of_tuples_once() {
    let output = run_cli(OWNED, "owned tuples", false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "584355");
    if command_available("clang") {
        let (success, stdout, stderr) = native_cli(OWNED, "owned tuples");
        assert!(success, "{stderr}");
        assert_eq!(stdout, "584355");
    }
    let reused = OWNED.replace("let kept = t.0;", "let kept = t.0;\n    let again = t.0;");
    let codes: Vec<_> = verify::verify(&program(&reused))
        .into_iter()
        .filter(|item| item.severity.is_error())
        .map(|item| item.code)
        .collect();
    assert_eq!(codes, ["SPX-O109"]);
}

#[test]
fn comments_stay_beside_their_source() {
    let source = "module test.c;\n// about pair\n@id(\"c.pair\")\nfn pair() -> (i64, i64)\n{\n    (1, 2)\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    // take both\n    let (a, b) = pair(); // done\n    a + b\n}\n// end\n";
    let (program, comments) =
        semaprax::parse_with_comments(source, Path::new("tuples.spx")).unwrap();
    let text = format::comments::canonical_with_comments(&program, &comments);
    for placed in [
        "// about pair\n@id(\"c.pair\")",
        "// take both\n    let _if1 = pair();",
        "let b = _if1.second;\n    // done\n    a + b",
    ] {
        assert!(text.contains(placed), "{placed}\n{text}");
    }
    assert!(text.ends_with("// end\n"), "{text}");
    let (again, comments) = semaprax::parse_with_comments(&text, Path::new("tuples.spx")).unwrap();
    assert_eq!(
        format::comments::canonical_with_comments(&again, &comments),
        text
    );
}

fn refused(declarations: &str, statements: &str) -> semaprax::diagnostic::Diagnostic {
    let source = format!(
        "module test.r;\n{declarations}\n@id(\"r.pair\")\nfn pair() -> (i64, i64)\n{{\n    (1, 2)\n}}\n\
         @id(\"app.main\")\nfn main() -> i64\n{{\n{statements}\n}}\n"
    );
    match parse(&source, Path::new("tuples.spx")) {
        Err(diagnostic) => diagnostic,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted: {source}")),
    }
}

#[test]
fn nested_literal_names_stage_each_leaf_before_binding() {
    let source = r#"module test.nested;

permit { process.stdout.write }

@id("app.mark")
fn mark(n: i64) -> i64
    uses { process.stdout.write }
{
    println(n);
    n
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let (a, (b, c)) = (1, (2, 3));
    let ((x, _), (mut y, t)) = ((mark(a), mark(b)), (mark(c), "ok"));
    y += x;
    println("{} {}", t, y);
    a * 100 + b * 10 + c
}
"#;
    let text = canonical(source);
    assert!(!text.contains("record Tuple"), "{text}");
    super::printing_web::default_prints(source, 123, "1\n2\n3\nok 4\n");
    for (body, code) in [
        ("let (a, (b, c)) = (1, (2, 3, 4)); a", "SPX-P106"),
        ("let (a, (b, c)) = (1, 2); a", "SPX-P105"),
        ("let (a, (b, c)) = (1, (a, 3)); b", "SPX-T202"),
    ] {
        assert_eq!(refused("", body).code, code, "{body}");
    }
}

#[test]
fn a_fresh_tuple_or_record_gives_up_its_text_once() {
    let source = r#"module test.fresh;

permit { process.stdout.write }

@id("app.note")
record Note {
    @id("app.note.n")
    n: i64,
    @id("app.note.text")
    text: string,
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    println((2, "a").1);
    println(Note { n: 3, text: "b" }.text);
    println(("unused", "c").1);
    Note { n: 4, text: "unused" }.n
}
"#;
    canonical(source);
    super::printing_web::default_prints(source, 4, "a\nb\nc\n");
}

#[test]
fn other_tuple_shapes_are_refused() {
    for (declarations, statements, code, help) in [
        // Element counts and element types.
        ("", "let t = (1, 2, 3, 4, 5); 0", "SPX-P106", "record"),
        ("", "let t = (1,); 0", "SPX-P106", "2 to 4"),
        ("", "let t = ((1, 2), 3); 0", "SPX-P106", "let t: (i64, i64)"),
        ("", "let t: (i64, (i64, i64)) = (1, pair()); 0", "SPX-P105", "record"),
        ("", "let t: (i64, Bytes) = (1, 2); 0", "SPX-P105", "record"),
        // Every element needs a name.
        ("", "let (a, b, c) = pair(); a", "SPX-P106", "skips one"),
        ("", "let (a, b) = (1, 2, 3); a", "SPX-P106", "skips one"),
        ("", "let ((a, b), c) = pair(); a", "SPX-P105", "plain names"),
        // The source must show the type.
        ("", "let v = vec_push<i64>(vec_with_capacity<i64>(1usize), 1); let t = (vec_get<i64>(v, 0usize), 2); 0", "SPX-P106", "let t: (i64, i64)"),
        // A name keeps its owner.
        ("@id(\"r.t\") record TupleI64I64 { @id(\"r.t.x\") x: i64, }", "0", "SPX-P106", "rename"),
    ] {
        let diagnostic = refused(declarations, statements);
        assert_eq!(diagnostic.code, code, "{statements}: {diagnostic}");
        assert!(
            diagnostic.help.as_deref().unwrap_or_default().contains(help),
            "{statements}: {diagnostic}"
        );
    }
    // Names of the list are not in scope in its own value.
    assert_eq!(refused("", "let (a, b) = (1, a); b").code, "SPX-T202");
    assert_eq!(refused("", "let t = pair(); t.2").code, "SPX-T214");
    let typed = refused("", "let t: (i64, bool) = (1, 2); t.0");
    assert!(typed.code.starts_with("SPX-T"), "{typed}");
    // `match pair() { (a, b) => a, }` is a match on a tuple now (#3054).
}

/// An imported record of the same name is the tuple type of this module.
#[test]
fn an_imported_tuple_record_is_not_declared_again() {
    let source = "module test.i;\nuse type @id(\"o.tuple_i64_i64\") from o as TupleI64I64;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let t: (i64, i64) = (1, 2);\n    t.0\n}\n";
    let text = format::canonical(&program(source));
    assert!(!text.contains("record"), "{text}");
    assert!(
        text.contains("let t: TupleI64I64 = TupleI64I64 {"),
        "{text}"
    );
}

/// The files of a Project as `fmt` prints them.
fn printed(sources: &[&str]) -> Vec<String> {
    let records = semaprax::ProjectRecords::of(sources.iter().copied());
    sources
        .iter()
        .map(|source| semaprax::formatted_among(source, "file.spx", &records).unwrap())
        .collect()
}

const SHARED_CORE: &str =
    "module t.core;\n@id(\"t.pair\")\nfn pair(n: i64) -> (i64, string)\n{\n    (n, \"abc\")\n}\n";
const SHARED_MORE: &str = "module t.more;\n@id(\"t.other\")\nfn other(n: i64) -> (i64, string)\n{\n    (n + 1, \"de\")\n}\n";
const SHARED_APP: &str = "module t.app;\nuse function @id(\"t.pair\") from t.core as pair;\nuse function @id(\"t.other\") from t.more as other;\n// starts here\n@id(\"t.main\")\nfn main() -> i64\n{\n    let (a, t) = pair(3);\n    let (b, u): (i64, string) = other(a);\n    b + string_len(t) + string_len(u)\n}\n";

/// Functions of two files that return the same tuple share one record with
/// their caller: the first file declares it and the others import it (#3057).
#[test]
fn a_tuple_between_files_of_a_project_is_one_record() {
    let import = "use type @id(\"t.core.tuple_i64_string\") from t.core as TupleI64String;\n";
    let texts = printed(&[SHARED_APP, SHARED_CORE, SHARED_MORE]);
    let [app, core, more] = texts.as_slice() else {
        panic!("three files");
    };
    assert!(core.contains("record TupleI64String {"), "{core}");
    for text in [app, more] {
        assert_eq!(text.matches(import).count(), 1, "{text}");
        assert!(!text.contains("record "), "{text}");
    }
    assert!(app.contains("let _if1 = pair(3);"), "{app}");
    assert_eq!(app.matches("// starts here").count(), 1, "{app}");
    // What it prints stays, and is the canonical text of each file alone.
    assert_eq!(printed(&[app, core, more]), texts);
    for text in &texts {
        assert_eq!(
            &format::canonical(&program(text)),
            &text.replace("// starts here\n", "")
        );
    }

    // Files that were formatted alone each declare the record.
    let alone = |source: &str| semaprax::formatted_in_project(source, "file.spx").unwrap();
    let typed = SHARED_APP.replace("(a, t) =", "(a, t): (i64, string) =");
    let apart = [alone(&typed), alone(SHARED_CORE), alone(SHARED_MORE)];
    assert!(apart
        .iter()
        .all(|text| text.contains("record TupleI64String {")));
    let joined = printed(&[&apart[0], &apart[1], &apart[2]]);
    assert_eq!(joined[1..], texts[1..]);
    assert_eq!(
        joined[0],
        app.replace("let _if1 =", "let _if1: TupleI64String =")
    );
}

/// Without the other file the type has to stand there, and a record that a
/// person wrote stays theirs.
#[test]
fn a_tuple_between_files_changes_no_authored_record() {
    let refused = parse(SHARED_APP, Path::new("file.spx")).unwrap_err();
    assert_eq!(refused.code, "SPX-P106");
    let help = refused.help.as_deref().unwrap_or_default();
    assert!(help.contains("semaprax fmt"), "{help}");

    let own = "module t.core;\n@id(\"t.entry\")\nrecord TupleI64String {\n    @id(\"t.entry.first\")\n    first: i64,\n    @id(\"t.entry.second\")\n    second: string,\n}\n@id(\"t.pair\")\nfn pair(n: i64) -> (i64, string)\n{\n    (n, \"abc\")\n}\n";
    let texts = printed(&[SHARED_APP, own, SHARED_MORE]);
    assert!(texts[1].contains("@id(\"t.entry\")\nrecord TupleI64String {"));
    assert!(texts.iter().all(|text| !text.contains("use type")));

    // Two files that share no function keep their own records.
    let apart = printed(&[SHARED_CORE, SHARED_MORE]);
    assert!(apart
        .iter()
        .all(|text| text.contains("record TupleI64String {")));
}

/// `return (…)` returns, unless the file has its own function of that name.
#[test]
fn a_function_named_return_keeps_its_calls() {
    let source = "module test.ret;\n@id(\"r.r\")\nfn return(a: i64, b: i64) -> i64\n{\n    a - b\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let _ = 1;\n    return (9, 2)\n}\n";
    engines_return(source, "call", 7);
    let own = "module test.ret;\n@id(\"app.main\")\nfn main() -> i64\n{\n    if 1 < 2 {\n        return (3 + 4) * 2;\n    }\n    0\n}\n";
    engines_return(own, "return", 14);
}

/// Interpreter and native C agree, and canonical text means the same program.
fn owned_engines_return(source: &str, expected: &str) {
    canonical(source);
    let output = run_cli(source, "owned tuples", false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{source}\n{stderr}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    if command_available("clang") {
        let (success, stdout, stderr) = native_cli(source, "owned tuples");
        assert!(success, "{source}\n{stderr}");
        assert_eq!(stdout, expected, "{source}");
    }
}

fn split_main(statements: &str) -> String {
    format!(
        "module test.loops;\n@id(\"l.pair\")\nfn pair(n: i64) -> (string, i64)\n{{\n    (\"ab\", n)\n}}\n\
         @id(\"l.once\")\nfn once(n: i64) -> i64\n{{\n    let (s, k): (string, i64) = pair(n);\n    let mut t = 0;\n    for c in s {{\n        t += 1;\n        return 5;\n    }}\n    t + k\n}}\n\
         @id(\"app.main\")\nfn main() -> i64\n{{\n    {statements}\n}}\n"
    )
}

/// The text a tuple held can be looped over, and so can any other text after a
/// part of the tuple was moved (#2953).
#[test]
fn text_from_a_tuple_can_be_looped_over() {
    for (statements, expected) in [
        ("let (s, k) = pair(3); let mut t = 0; for c in s { t += k; } t", "6"),
        ("let (s, k): (string, i64) = pair(3); let mut t = 0; for c in s { if c == 'b' { break; } t += k; } t", "3"),
        ("let p = pair(3); let s = p.0; let mut t = 0; for c in s { t += p.1; } t + string_len(s)", "8"),
        ("let (s, k) = pair(1); let u = \"xyz\"; let mut t = k; for c in u { t += 1; } t + string_len(s)", "6"),
        ("let c = true; let (s, k) = (if c { \"abc\" } else { \"d\" }, 2); let mut t = 0; for ch in s { t += k; } t", "6"),
        ("once(1)", "5"),
    ] {
        owned_engines_return(&split_main(statements), expected);
    }
    // Moving a part inside the loop still changes the loop's ownership.
    let moved = split_main(
        "let p = pair(3); let mut t = 0; while t < 1 { let s = p.0; t += string_len(s); } t",
    );
    assert!(verify::verify(&program(&moved))
        .iter()
        .any(|error| error.code == "SPX-T252"));
    let twice = split_main(
        "let p = pair(3); let s = p.0; let mut t = 0; for c in s { let again = p.0; t += 1; } t",
    );
    assert!(verify::verify(&program(&twice))
        .iter()
        .any(|error| error.severity.is_error()));
}

/// An assigned name keeps its text until the assignment releases it (#2955).
#[test]
fn strings_can_be_swapped() {
    for (statements, expected) in [
        ("let mut a = \"ab\"; let mut b = \"xyz\"; (a, b) = (b, a); string_len(a) * 10 + string_len(b)", "32"),
        ("let mut a = \"ab\"; let mut n = 0; for i in 0..3 { (a, n) = (a + \"-\", n + string_len(a)); } string_len(a) * 10 + n", "59"),
        ("let mut a = \"ab\"; let mut b = \"x\"; (a, b) = (b + a, a); string_len(a) * 10 + string_len(b)", "32"),
    ] {
        owned_engines_return(&split_main(statements), expected);
    }
    // A name that is taken and then assigned gives a copy away.
    owned_engines_return(
        &split_main("let mut a = string_from_i64(12); let t = a + \"x\"; a = t; string_len(a)"),
        "3",
    );
}

#[test]
fn a_parenthesized_return_leaves_a_loop() {
    for (body, expected) in [
        ("for i in 0..9 { if i == n { return (i + 1) * 2; } } 0", 8),
        (
            "let mut i = 0; while i < 9 { i += 1; if i > n { return (i, 1).0; } } 0",
            4,
        ),
    ] {
        let source = format!(
            "module test.ret;\n@id(\"r.f\")\nfn f(n: i64) -> i64\n{{\n    {body}\n}}\n@id(\"r.g\")\nfn g(n: i64) -> (i64, i64)\n{{\n    for i in 0..n {{ if i == 2 {{ return (i, n); }} }}\n    (0, 0)\n}}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    f(3) + g(3).0 * 100 + g(1).1\n}}\n"
        );
        canonical(&source);
        engines_return(&source, body, expected + 200);
    }
}

const MEMO: &str = "fn fib(n: i64, memo: Vec<Option<i64>>) -> (i64, Vec<Option<i64>>) {\n    let mut m = memo;\n    if n < 2 { return (n, m); }\n    if let Some(v) = m[n] { return (v, m); }\n    let (a, m1) = fib(n - 1, m);\n    let (b, m2) = fib(n - 2, m1);\n    let mut out = m2;\n    out[n] = Some(a + b);\n    (a + b, out)\n}\n\nfn make(n: i64) -> (Vec<i64>, Map<string, i64>, string) {\n    let mut xs: Vec<i64> = [];\n    let mut m: Map<string, i64> = Map::new();\n    for i in 0..n { xs.push(i); }\n    m[\"n\"] = n;\n    (xs, m, \"made\")\n}\n\nfn main() {\n    let memo: Vec<Option<i64>> = [None; 60];\n    let (v, m) = fib(50, memo);\n    println(v);\n    println(m[10].unwrap_or(-1));\n    println(m[59].is_none());\n    let (xs, counts, name) = make(3);\n    println(\"{} {} {}\", xs.len(), counts[\"n\"], name);\n}\n";

/// A tuple holds a list, a map, a set or an `Option` (#3055): the record of
/// the tuple has that field, and the destructuring moves it out once.
#[test]
fn a_tuple_holds_a_list_and_a_map() {
    let text = canonical(MEMO);
    for explicit in [
        "record TupleI64InVec1_InOption1_I64 {",
        "second: Vec<Option<i64>>,",
        "record TupleInVec1_I64InMap2_StringI64String {",
        "second: Map<string, i64>,",
    ] {
        assert!(text.contains(explicit), "{explicit}\n{text}");
    }
    assert_eq!(canonical(&text), text);
    let printed = semaprax::formatted(MEMO, "tuples.spx").unwrap();
    assert!(printed.contains("-> (i64, Vec<Option<i64>>)"), "{printed}");
    assert!(!printed.contains("record Tuple"), "{printed}");
    // `fmt` gives a `main` without `@id` the identity of its module, so the
    // graphs agree for the source with that identity.
    let named = MEMO.replace("fn main()", "@id(\"tuples.main\")\nfn main()");
    assert_eq!(
        graph::to_json(&program(&named)).unwrap(),
        graph::to_json(&program(&printed)).unwrap()
    );
    let expected = "12586269025\n55\ntrue\n3 3 made";
    let output = run_cli(MEMO, "memo tuples", false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    if command_available("clang") {
        let (success, stdout, stderr) = native_cli(MEMO, "memo tuples");
        assert!(success, "{stderr}");
        assert_eq!(stdout, expected);
    }
}
