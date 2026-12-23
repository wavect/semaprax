//! A `str` view beside `+`, `==` and the `string_*` functions: the parser
//! spells the copy, or the `str` function that needs none.

use std::path::Path;

use super::{map_collections_v2::native_balances_owners, wasm_map_collections_v2 as wasm};
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse, verify};

const VIEWS: &str = r#"module test.views;

@id("views.group")
fn group() -> i64
{
    let names: Vec<string> = ["ann", "bob", "al"];
    let mut groups: Map<string, string> = map_new(8usize);
    for name in names {
        let key = string_slice(name, 0, 1);
        if map_contains(groups, key) {
            groups[key] = groups[key] + "," + name;
        } else {
            groups[key] = name;
        }
    }
    string_len(groups["a"])
}

@id("views.join")
fn join(words: borrow Vec<string>, separator: borrow str) -> string
{
    let mut out = "";
    for word in words {
        if string_len(out) > 0 {
            out += separator;
        }
        out += word;
    }
    out
}

@id("views.joined")
fn joined() -> i64
{
    let words: Vec<string> = ["red", "green", "blue"];
    let comma = ", ";
    let line = join(words, string_as_str(comma));
    if line == "red, green, blue" { string_len(words[1usize]) } else { 0 }
}

@id("views.greet")
fn greet(name: borrow str) -> string
    requires string_len(name) > 0 && name != "Bob"
{
    "Hello, " + name + "!" + name
}

@id("views.greeted")
fn greeted() -> i64
{
    let name = "Ada";
    let view = string_as_str(name);
    let text = greet(view);
    if text == "Hello, Ada!Ada" && view == name && "Ada" == view { 14 } else { 0 }
}

@id("views.parse")
fn parse() -> i64
{
    let lines: Vec<string> = ["x=4", " y=38 ", "none", ""];
    let mut total = 0;
    for line in lines {
        let at = string_find(line, "=", 0);
        if string_is_empty(line) || at < 0 {
            continue;
        }
        let value = string_slice(line, at + 1, string_len(line));
        match string_to_i64(string_trim(value)) {
            Some(n) => { total += n; 0 },
            None => 0,
        };
        total += string_len(string_trim(line)) * 100;
    }
    let accent = "é";
    let seen = string_as_str(accent);
    total + string_len_chars(seen)
}

@id("views.search")
fn search() -> i64
{
    let paths: Vec<string> = ["src/a.rs", "docs/b.md", "src/c.md"];
    let mut found = "";
    let mut exact = 0;
    for path in paths {
        if string_starts_with(path, "src/") && string_contains(path, ".rs") {
            found = path + ";" + found;
        }
        if path == "docs/b.md" || string_compare(path, "src/b") > 0 {
            exact += 1;
        }
    }
    string_len(found) * 10 + exact
}

@id("views.split")
fn split(view: borrow str, separator: borrow str) -> i64
{
    let text = string_from_str(view);
    let mut start = 0;
    let mut parts = 0;
    loop {
        let end = string_find(text, separator, start);
        parts += 1;
        if end < 0 {
            break;
        }
        start = end + 1;
    }
    parts
}

@id("views.parts")
fn parts() -> i64
{
    let text = "red,green,blue";
    let comma = ",";
    split(string_as_str(text), string_as_str(comma))
}

@id("views.stop")
fn stop() -> i64
{
    let words: Vec<string> = ["long", "é"];
    let mut out = "";
    for word in words {
        let held = "<" + word;
        out += string_slice(word, 0, 1) + held;
    }
    string_len(out)
}

@id("views.initial")
fn initial(name: borrow str) -> i64
{
    if string_slice(name, 0, 1) == "z" { 100 } else { 0 }
}

@id("views.repeats")
fn repeats() -> i64
{
    let words: Vec<string> = ["b", "a", "b", " "];
    let mut seen: Map<string, bool> = map_new(4usize);
    let mut counts = map_new<string, i64>(4usize);
    let mut skipped = 0;
    for word in words {
        counts = map_add(counts, word, 1);
        let clean = string_trim(word);
        if string_is_empty(clean) {
            continue;
        }
        let marked = clean + "!";
        let found = string_len_chars(word);
        skipped += string_len(marked) - 2 + (found as usize as i64) * 0;
        if map_has(seen, word) {
            skipped += 1;
            continue;
        }
        seen[word] = true;
    }
    let name = "zoe";
    initial(string_as_str(name)) + skipped * 10 + counts["b"]
}

@id("app.main")
fn main() -> i64
{
    group()
}
"#;

const CASES: &[(&str, &str)] = &[
    ("views.group", "ok|6"),
    ("views.joined", "ok|5"),
    ("views.greeted", "ok|14"),
    ("views.parse", "ok|743"),
    ("views.search", "ok|92"),
    ("views.parts", "ok|3"),
    ("views.repeats", "ok|112"),
    ("views.stop", "semaprax.text.v1|2"),
];

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("views.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn refusal(source: &str) -> Diagnostic {
    match parse(source, Path::new("views.spx")) {
        Err(diagnostic) => diagnostic,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted:\n{source}")),
    }
}

fn body(statements: &str) -> String {
    format!("module test.v;\n@id(\"f\")\nfn f(view: borrow str) -> i64\n{{\n{statements}\n}}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n")
}

fn starting_at(id: &str) -> String {
    let main = "{\n    group()\n}";
    assert!(VIEWS.contains(main));
    let name = id.trim_start_matches("views.");
    VIEWS.replace(main, &format!("{{\n    {name}()\n}}"))
}

#[test]
fn text_views_print_the_copy_or_the_view_function() {
    let written = program(VIEWS);
    let errors = verify::verify(&written);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&written);
    for form in [
        "= string_from_str(name); string_slice(_if",
        "out = string_concat(out, string_from_str(separator));",
        "out = string_concat(out, string_from_str(word));",
        "requires str_len_bytes(name) > 0 && name != str\"Bob\"",
        "string_concat(string_concat(string_concat(\"Hello, \", string_from_str(name)), \"!\"), string_from_str(name))",
        "str_len_bytes(vec_str_at(words, 1usize))",
        "view == string_as_str(name)",
        "str\"Ada\" == view",
        "= string_from_str(line); string_find(_if",
        "str_is_empty(line)",
        "= string_from_str(line); string_trim(_if",
        "path == str\"docs/b.md\"",
        "= string_from_str(path); string_compare(_if",
        "counts = map_add(counts, _if",
        "string_slice(string_from_str(name), 0, 1)",
        "string_concat(string_concat(string_from_str(path), \";\"), found)",
        "= string_from_str(separator); string_find(text, _if",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    // An owned operand is never copied.
    for copied in [
        "string_from_str(string_as_str(",
        "string_from_str(out)",
        "string_from_str(text)",
    ] {
        assert!(!canonical.contains(copied), "{copied}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn text_views_agree_on_every_engine() {
    for (id, expected) in CASES {
        let source = starting_at(id);
        // The command admits `Vec<string>` parameters; the frozen library
        // interpreter does not.
        let output = crate::probes::run_cli(&source, "text-views", false);
        let (stream, wanted) = match expected.split_once('|').unwrap() {
            ("ok", value) => (&output.stdout, value.to_owned()),
            (domain, code) => (&output.stderr, format!("{domain}/{code}")),
        };
        let observed = String::from_utf8_lossy(stream);
        assert!(
            observed
                .split_whitespace()
                .any(|word| word == wanted || word.ends_with(&format!("/{wanted}"))),
            "{id}: {observed}{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    native_balances_owners(VIEWS, CASES);
}

#[test]
fn text_views_settle_on_core_wasm() {
    for (id, expected) in CASES {
        let (domain, value) = expected.split_once('|').unwrap();
        let probe = if domain == "ok" {
            format!("if(instance.exports.semaprax_main()!=={value}n)throw Error('{id} changed');")
        } else {
            format!("let failed=false;try{{instance.exports.semaprax_main();}}catch(error){{const status=semanticStatus(error);if(status===null||status.domain_id!=={domain:?}||status.code!=={value})throw error;failed=true;}}if(!failed)throw Error('{id} did not fail');")
        };
        wasm::run_with(&starting_at(id), &probe, 3, 12);
    }
}

/// One text copied again in every pass would cost quadratic time.
#[test]
fn a_copy_repeated_by_a_loop_is_refused() {
    for statements in [
        "let mut at = 0; while at < 3 { at = string_find(view, \"a\", at) + 1; } at",
        "let mut at = 0; while string_find(view, \"a\", at) >= 0 { at += 1; } at",
        "let mut n = 0; for i in 0..3 { n += string_len(string_slice(view, i, i + 1)); } n",
        "loop { let t = string_trim(view); break; } 0",
    ] {
        let found = refusal(&body(statements));
        assert_eq!(found.code, "SPX-T205", "{statements}: {found}");
        assert!(found.message.contains("every pass"), "{found}");
        let help = found.help.unwrap();
        assert!(
            help.contains("`let text = string_from_str(view);`"),
            "{help}"
        );
    }
    let nested = refusal(&body(
        "let words: Vec<string> = [\"ab\"]; let mut n = 0; for word in words { for i in 0..2 { n += string_len(string_slice(word, i, i + 1)); } } n",
    ));
    assert!(nested.message.contains("copy all of `word`"), "{nested}");
    let owner = refusal(&body(
        "let s = \"ab\"; let mut n = 0; for i in 0..2 { n += string_len(string_slice(string_as_str(s), i, i + 1)); } n",
    ));
    assert!(owner.help.unwrap().contains("`string_slice(s, …)`"));
    for accepted in [
        "let mut n = 0; for i in 0..string_len(string_trim(view)) { n += i; } n",
        "let mut n = 0; for i in 0..3 { n += string_len(view); if view == \"a\" { n += 1; } } n",
        "let mut out = \"\"; for i in 0..3 { out += view; } string_len(out)",
        "let mut n = 0; for i in 0..3 { n += i; } n + string_len(string_slice(view, 0, 1))",
    ] {
        let errors = verify::verify(&program(&body(accepted)));
        assert!(errors.is_empty(), "{accepted}: {errors:?}");
    }
}

#[test]
fn other_operands_keep_their_refusals() {
    for (statements, code, fix) in [
        (
            "string_byte_at(view, 0)",
            "SPX-T205",
            "`str_byte_at(view, index)`",
        ),
        ("let n = view + 1; 0", "SPX-T208", ""),
        ("let n = view - \"a\"; 0", "SPX-T250", ""),
        (
            "let parts = string_split(view, \",\"); 0",
            "SPX-T203",
            "std.text.ops.split",
        ),
    ] {
        let found = refusal(&body(statements));
        assert_eq!(found.code, code, "{statements}: {found}");
        assert!(found.help.unwrap_or_default().contains(fix), "{statements}");
    }
    let contract = "module test.v;\n@id(\"f\")\nfn f(a: borrow str) -> i64\n    requires string_len(string_trim(a)) > 0\n{\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let found = refusal(contract);
    assert_eq!(found.code, "SPX-T205", "{found}");
    assert!(found.help.unwrap().contains("string_from_str(view)"));
}

fn command(statements: &str) -> String {
    format!("module test.args;\npermit {{ process.args.read, process.stdout.write }}\n\n@id(\"t.size\")\nfn size(n: i64, text: borrow str) -> i64\n{{\n    n + str_len_bytes(text)\n}}\n\n@id(\"t.zero\")\nfn zero() -> i64\n{{\n    0\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n    uses {{ process.args.read, process.stdout.write }}\n{{\n    {statements}\n}}\n")
}

/// A view that the host returns gets its name from the parser, in the order of
/// the operands, and a failed lookup keeps its own status.
#[test]
fn host_views_may_be_passed_directly() {
    let dir = crate::temp_dir::TempDir::new("host-views");
    let path = dir.join("main.spx");
    for (statements, code) in [
        ("string_len(string_from_str(arg_utf8(0usize)))", 3),
        ("let first = string_from_str(arg_utf8(0usize)); let both = first + \"!\"; string_len(both)", 4),
        ("str_len_bytes(arg_utf8(0usize))", 3),
        ("size(2, arg_utf8(1usize))", 4),
        ("if str_starts_with(arg_utf8(0usize), arg_utf8(1usize)) { 1 } else { 0 }", 1),
        ("let t = \"xabc\"; if t.contains(arg_utf8(0usize)) { 1 } else { 0 }", 1),
        ("let mut n = 0; let mut i = 0usize; while str_len_bytes(arg_utf8(i)) > 2 { i += 1usize; n += 1; } n", 1),
        ("let mut n = 0; for i in 0usize..args_len() { if i < 1usize { n += string_len(string_from_str(arg_utf8(i))); } } n", 3),
        ("if byte_len(str_as_bytes(arg_utf8(1usize))) == 2usize { 7 } else { 0 }", 7),
        ("let t = \"ab\"; let v = string_as_str(t); str_len_bytes(arg_utf8(0usize)) + str_len_bytes(v)", 5),
        ("size(zero(), arg_utf8(0usize))", 3),
        ("println(arg_utf8(0usize)); 0", 0),
        ("string_len(string_from_str(arg_utf8(9usize)))", 1),
    ] {
        let source = command(statements);
        let short = program(&source);
        let errors = verify::verify(&short);
        assert!(errors.is_empty(), "{statements}: {errors:?}");
        let canonical = format::canonical(&short);
        let direct = ["(arg_utf8(", ", arg_utf8("]
            .iter()
            .any(|call| canonical.contains(call));
        assert_eq!(direct, statements.contains("zero()"), "{canonical}");
        let explicit = program(&canonical);
        assert_eq!(format::canonical(&explicit), canonical);
        assert_eq!(graph::to_json(&short).unwrap(), graph::to_json(&explicit).unwrap());
        std::fs::write(&path, &source).unwrap();
        for native in [false, true] {
            if native && !crate::backend_tools::command_available("clang") {
                continue;
            }
            let mut run = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"));
            run.arg("run").arg(&path).env("TMPDIR", dir.path());
            if native {
                run.arg("--native");
            }
            let output = run.args(["--", "abc", "ab"]).output().unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(code), "{native} {statements}: {stderr}");
            assert_eq!(stderr.contains("semaprax.command-input.v1"), statements.contains('9'), "{stderr}");
        }
    }
    dir.close().unwrap();
}

/// Where naming the view would move it in front of other work, the refusal is
/// at the argument and names the `let`.
#[test]
fn a_host_view_after_other_work_is_refused_at_the_argument() {
    for (statements, code, at) in [
        ("let t = \"ab\"; let v = string_as_str(t); size(zero(), arg_utf8(0usize)) + str_len_bytes(v)", "SPX-H006", "arg_utf8("),
        (
            "let t = \"a\"; str_len_bytes(string_as_str(string_trim(t)))",
            "SPX-T266",
            "string_as_str(",
        ),
    ] {
        let source = command(statements);
        let program = program(&source);
        let found = verify::verify(&program)
            .into_iter()
            .next()
            .or_else(|| semaprax::hir::resolve(&program).err()?.into_iter().next())
            .unwrap();
        assert_eq!(found.code, code, "{found}");
        let span = found.span.unwrap();
        assert!(source[span.start..].starts_with(at), "{found}");
        assert!(found.help.unwrap().contains("let"), "{statements}");
    }
}
