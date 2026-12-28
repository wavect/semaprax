//! `text.contains(x)`, `v.len()` and `v.push(x);`: parse-level spellings of the
//! compiler-owned functions.

use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse, verify, wasm};
use std::path::Path;
use std::process::Command;

/// `text.owned` uses owned text only, which Core Wasm admits as well.
const TEXT: &str = r#"module test.method_text;

@id("text.name")
fn name(count: i64) -> string
{
    "n" + string_from_i64(count)
}

@id("text.checked")
fn checked(text: string) -> string
    requires text.contains("b")
    ensures !result.is_empty()
{
    text
}

@id("text.view")
fn view(text: borrow str, other: borrow str, tail: string) -> i64
    requires !text.is_empty() && text.starts_with(other)
    requires text.contains("b")
    requires tail.starts_with("c")
{
    let copy = text.to_string();
    let a = if text.contains(other) { 1 } else { 0 };
    let b = if text.contains("cd") && !text.starts_with("b") { 10 } else { 0 };
    let c = if text.contains(tail) && copy.contains(text) { 100 } else { 0 };
    let d = if tail.starts_with("c") { string_len(copy) * 1000 } else { 0 };
    a + b + c + d
}

@id("text.owned")
fn owned() -> i64
{
    let word = "abcd";
    let mut found = 0;
    for round in 0..3 {
        let next = name(round);
        if word.contains("bc") && next.starts_with("n1") {
            found += 1;
        }
        if !next.is_empty() && name(round).contains("n") {
            found += 10;
        }
    }
    let mut grown = "".to_string();
    while grown.is_empty() || !grown.contains("xxx") {
        grown += "x";
    }
    let kept = word.to_string();
    if kept == word && grown == "xxx" && "é😀".contains("😀") { found } else { 0 }
}

@id("text.main")
fn main() -> i64
{
    let word = checked("abcd");
    let head = "ab".to_string();
    let sum = view(word.as_str(), head.as_str(), "cd");
    if word.as_str().starts_with(head.as_str()) && word.contains(head.as_str()) { sum + owned() } else { 0 }
}
"#;

const LISTS: &str = r#"module test.method_lists;

@id("counter")
class Counter {
    @id("counter.value")
    value: i64,

    @id("counter.len")
    fn len(self: Counter) -> i64
    {
        self.value
    }

    @id("counter.push")
    fn push(self: Counter, more: i64) -> i64
    {
        self.value + more
    }

    @id("counter.contains")
    fn contains(self: Counter, text: string) -> bool
    {
        string_len(text) == self.value
    }
}

@id("lists.sum")
fn sum(values: borrow Vec<i64>) -> i64
    requires !values.is_empty()
{
    let mut total = 0;
    for i in 0usize..values.len() {
        total += values[i];
    }
    total
}

@id("lists.main")
fn main() -> i64
{
    let mut squares = vec_with_capacity<i64>(4usize);
    let mut names: Vec<string> = vec_with_capacity<string>(2usize);
    for i in 0..4 {
        if i > 1 { squares.push(i * i); } else { squares.push(i); }
    }
    names.push("ab");
    names.push(names_tail());
    let mut hits = 0;
    for item in names {
        if item.contains("b") { hits += 1; }
    }
    if names[1].starts_with("bc") { hits += 10; }
    let inner = if hits > 0 { let same = "text"; if same.contains("ex") { 100 } else { 0 } } else { 0 };
    let outer = if hits > 0 { let same = [7, 8, 9]; i64_from_usize(same.len()) * 1000 } else { 0 };
    let twice = fn(same: i64) -> i64 { same + same };
    let same = Counter { value: 2 };
    let both = same.len() + same.push(3) + if same.contains("xy") { 1 } else { 0 };
    let counts = i64_from_usize(names.len() + squares.len());
    let total = sum(squares);
    total + hits + inner + outer + twice(both) + counts * 10000
}

@id("lists.tail")
fn names_tail() -> string
{
    "bcd"
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("methods.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn body(statements: &str) -> String {
    format!("module test.m;\n@id(\"make\")\nfn make() -> string\n{{\n    \"made\"\n}}\n@id(\"items\")\nfn items() -> Vec<i64>\n{{\n    [1]\n}}\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n")
}

fn refusal(source: &str) -> Diagnostic {
    match parse(source, Path::new("methods.spx")) {
        Err(diagnostic) => diagnostic,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted:\n{source}")),
    }
}

/// The written program, its canonical text and that text parsed again are one
/// program.
fn assert_explicit(source: &str, explicit: &[&str]) -> String {
    let written = program(source);
    let errors = verify::verify(&written);
    assert!(
        !errors.iter().any(|item| item.severity.is_error()),
        "{errors:?}\n{source}"
    );
    let canonical = format::canonical(&written);
    for form in explicit {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    let reparsed = program(&canonical);
    assert_eq!(format::canonical(&reparsed), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    canonical
}

fn run(source: &str, native: bool) -> (bool, String) {
    let output = crate::probes::run_cli(source, "method-calls", native);
    let text = if output.status.success() {
        &output.stdout
    } else {
        &output.stderr
    };
    (
        output.status.success(),
        String::from_utf8_lossy(text).trim().to_owned(),
    )
}

fn agree(source: &str, expected: &str) {
    assert_eq!(run(source, false), (true, expected.to_owned()));
    if command_available("clang") {
        assert_eq!(run(source, true), (true, expected.to_owned()));
    }
}

#[test]
fn method_calls_on_text_are_the_functions_on_every_engine() {
    assert_explicit(
        TEXT,
        &[
            "requires string_contains(text, \"b\")",
            "ensures !string_is_empty(result)",
            "requires string_starts_with(tail, \"c\")",
            "requires !str_is_empty(text) && str_starts_with(text, other)",
            "let copy = string_from_str(text);",
            "str_contains(text, other)",
            "str_contains(text, string_as_str(tail))",
            "str_contains(string_as_str(copy), text)",
            "string_starts_with(tail, \"c\")",
            "str_starts_with(string_as_str(word), string_as_str(head))",
            "str_contains(string_as_str(word), string_as_str(head))",
            "!string_is_empty(next) && string_contains(name(round), \"n\")",
            "while string_is_empty(grown) || !string_contains(grown, \"xxx\")",
            "let mut grown = \"\";",
            "let kept = string_from_str(string_as_str(word));",
            "string_contains(\"é😀\", \"😀\")",
        ],
    );
    // 1 + 10 + 100 + 4000, then 1 + 3 * 10.
    agree(TEXT, "4142");
    if command_available("node") {
        let ids = ["text.owned".to_owned()];
        let artifact = wasm::internal_strings::emit_text_toolkit_module(
            &program(TEXT),
            &ids,
            Default::default(),
        )
        .unwrap();
        let mut fixture = Fixture::new(TEXT);
        fixture.write("app.wasm", artifact.wasm_bytes());
        fixture.write("runtime.mjs", artifact.runtime_source());
        let script = fixture.write(
            "probe.mjs",
            "import {readFileSync} from 'node:fs';\nimport {instantiate} from './runtime.mjs';\nconst api=await instantiate(new Uint8Array(readFileSync('app.wasm')));\nconst r=api.call('text.owned');\nprocess.stdout.write(r.kind+' '+r.value);\n",
        );
        let output = Command::new("node")
            .current_dir(&fixture.root)
            .arg(script)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "success 31",
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        fixture.cleanup();
    }
}

/// A class method of the same name wins, and one name means what each block
/// declares.
#[test]
fn method_calls_on_vectors_are_the_functions() {
    let canonical = assert_explicit(
        LISTS,
        &[
            "requires !(vec_len<i64>(values) == 0usize)",
            "squares = vec_push<i64>(squares, i * i);",
            "names = vec_push<string>(names, \"ab\");",
            "names = vec_push<string>(names, names_tail());",
            "str_starts_with(vec_str_at(names, 1usize), ",
            "string_contains(same, \"ex\")",
            "vec_len<i64>(same)",
            "same.len() + same.push(3)",
            "same.contains(\"xy\")",
        ],
    );
    assert!(!canonical.contains("squares.push"), "{canonical}");
    // 14, hits 12, 100, 3000, twice 8, six elements.
    agree(LISTS, "63142");
}

/// `v.push(x);` reserves room when a vector of Copy scalars is full (#3020);
/// the function `vec_push` keeps its capacity failure.
#[test]
fn push_grows_and_the_function_keeps_the_capacity_failure() {
    let source = |push: &str| {
        body(&format!(
            "    let mut v = [1, 2];\n    v = vec_reserve_exact<i64>(v, 0usize);\n    {push}\n    i64_from_usize(v.len())"
        ))
    };
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        assert_eq!(run(&source("v.push(3);"), native), (true, "3".to_owned()));
        let explicit = run(&source("v = vec_push<i64>(v, 3);"), native);
        assert!(
            !explicit.0 && explicit.1.contains("semaprax.vec.v1"),
            "{explicit:?}"
        );
        if !native {
            assert!(
                explicit.1.contains("fault: vec_push<i64>(v, 3)"),
                "{explicit:?}"
            );
        }
    }
}

/// A `push` on one path needs no `else`, whatever owner was named after the
/// vector, and `return` or `break` may leave beside it.
#[test]
fn push_may_run_on_one_path_only() {
    let source = |start: i64| {
        format!(
            "module test.p;\n@id(\"grow\")\nfn grow(n: i64, tail: string) -> i64\n{{\n    let mut names: Vec<string> = vec_with_capacity<string>(4usize);\n    let mut sizes = vec_with_capacity<i64>(4usize);\n    let mut word = \"ab\";\n    if n == 0 {{ names.push(\"first\"); }}\n    if tail.contains(\"t\") {{ names.push(tail); }}\n    if names.is_empty() {{ return 0 - 1; }}\n    word = word + \"c\";\n    if word.contains(\"c\") && n < 2 {{ let size = string_len(word); sizes.push(size); names.push(word); }}\n    i64_from_usize(names.len()) * 10 + i64_from_usize(sizes.len())\n}}\n@id(\"main\")\nfn main() -> i64\n{{\n    grow({start}, \"tail\") * 1000 + grow(2, \"x\") + grow(1, \"t\")\n}}\n"
        )
    };
    // 3 names and 1 size, then the early return, then 2 names and 1 size.
    agree(&source(0), "31020");
    agree(&source(2), "10020");
    // A read inside the pushed argument no longer needs its own statement
    // (#2954): it gives the same result on every engine.
    let crossing = source(0).replace(
        "let size = string_len(word); sizes.push(size)",
        "sizes.push(string_len(word))",
    );
    agree(&crossing, "31020");
}

/// Two lists that both may grow, in either order and with an owner between
/// them: the first push leaves its list behind the second one.
#[test]
fn two_lists_grow_one_after_the_other() {
    let source = |statements: &str| {
        format!(
            "module test.p;\n@id(\"main\")\nfn main() -> i64\n{{\n    let mut a = [1];\n    let mut b: Vec<string> = [];\n    let mut c: Vec<i64> = [];\n{statements}\n    a[a.len() - 1usize] * 1000 + i64_from_usize(a.len()) * 100 + i64_from_usize(b.len()) * 10 + i64_from_usize(c.len())\n}}\n"
        )
    };
    for statements in [
        "    a.push(3);\n    b.push(\"x\");\n    c.push(4);",
        "    c.push(4);\n    b.push(\"x\");\n    a.push(3);",
        "    b.push(\"x\");\n    let t = \"y\";\n    a.push(string_len(t) + 2);\n    if a.len() > 1usize { c.push(4); }",
        "    let k = { a.push(3); let mut d = [5]; d.push(6); d.len() };\n    if k == 2usize { b.push(\"x\"); }\n    c.push(4);",
    ] {
        agree(&source(statements), "3211");
    }
}

#[test]
fn reading_methods_do_not_consume_the_receiver() {
    assert_explicit(
        &body("    let s = \"ab\";\n    let n = \"a\";\n    let a = s.is_empty() || s.contains(n) || s.starts_with(n);\n    let v = s.as_str();\n    let b = v.contains(n);\n    let c = s.to_string();\n    string_len(s) + string_len(n) + string_len(c)"),
        &["string_contains(s, n)", "str_contains(v, string_as_str(n))"],
    );
}

#[test]
fn a_type_parameter_is_an_element_type() {
    assert_explicit(
        "module test.g;\n@id(\"count\")\nfn count<T>(values: own Vec<T>) -> i64\n{\n    i64_from_usize(values.len())\n}\n@id(\"main\")\nfn main() -> i64\n{\n    count<i64>([1, 2])\n}\n",
        &["vec_len<T>(values)"],
    );
}

#[test]
fn unclear_methods_and_receivers_stay_refused_with_the_functions() {
    let text = "    let s = \"abc\";\n    let v = string_as_str(s);\n    let mut list = [1, 2];\n";
    assert_explicit(
        &body("    i64_from_usize(items().len())"),
        &["= items(); vec_len<i64>("],
    );
    for (statements, code, fixes) in [
        (
            "s.len()",
            "SPX-T203",
            [
                "`string_len(s)` counts UTF-8 bytes",
                "`string_len_chars(s)`",
            ],
        ),
        (
            "v.len()",
            "SPX-T203",
            [
                "`str_len_bytes(s)` counts UTF-8 bytes",
                "`string_len_chars(string_from_str(s))`",
            ],
        ),
        (
            "s.find(\"b\")",
            "SPX-T203",
            ["`string_find(s, needle, 0)`", "`-1`"],
        ),
        (
            "let t = s.trim();\n    0",
            "SPX-T203",
            ["`string_trim(s)`", "ASCII whitespace"],
        ),
        (
            "list.get(0usize)",
            "SPX-T203",
            ["`v[i]`", "`vec_get<i64>(v, i)`"],
        ),
        (
            "let more = list.push(3);\n    0",
            "SPX-T203",
            ["`items.push(x);`", "`let mut` name"],
        ),
        (
            "if make().contains(v) { 1 } else { 0 }",
            "SPX-T203",
            ["`string_contains(s, needle)`", "compiler-owned"],
        ),
        (
            "if s.contains() { 1 } else { 0 }",
            "SPX-T203",
            ["`string_contains(s, needle)`", "compiler-owned"],
        ),
    ] {
        let found = refusal(&body(&format!("{text}    {statements}")));
        assert_eq!(found.code, code, "{statements}: {found}");
        let help = found.help.clone().unwrap_or_default();
        for fix in fixes {
            assert!(help.contains(fix), "{statements}: {help}");
        }
    }
    for (statements, code) in [
        ("let fixed = [1];\n    fixed.push(2);\n    0", "SPX-U101"),
        ("list.push(3);", "SPX-P203"),
        ("if s.contains(4) { 1 } else { 0 }", "SPX-T205"),
        (
            "let n = 4;\n    if n.is_empty() { 1 } else { 0 }",
            "SPX-T203",
        ),
    ] {
        let found = refusal(&body(&format!("{text}    {statements}")));
        assert_eq!(found.code, code, "{statements}: {found}");
    }
}

/// Fields of a record are declared for its own clauses, not by an earlier
/// function that happens to use the same name.
#[test]
fn record_clauses_read_their_own_fields() {
    assert_explicit(
        "module test.r;\n@id(\"box\")\nclass Box2 {\n    @id(\"box.n\")\n    n: i64,\n\n    @id(\"box.is_empty\")\n    fn is_empty(self: Box2) -> bool\n    {\n        self.n == 0\n    }\n}\n@id(\"f\")\nfn f(item: string) -> bool\n    requires !item.is_empty()\n{\n    true\n}\n@id(\"r\")\nrecord R {\n    @id(\"r.item\")\n    item: Box2,\n}\n    requires !item.is_empty()\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n",
        &["requires !string_is_empty(item)", "requires !item.is_empty()"],
    );
}

/// `fmt` writes the calls into the modules of a Project, which then runs.
#[test]
fn method_calls_work_in_a_project() {
    let directory = crate::temp_dir::TempDir::new("project-method-calls");
    std::fs::create_dir(directory.join("src")).unwrap();
    std::fs::write(
        directory.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"demo\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"demo.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"demo.tests\"]\n\n[exports]\nweb = []\n",
    )
    .unwrap();
    for (name, source) in [
        ("app", "module demo.app;\nuse function @id(\"demo.score\") from demo.core as score;\n\n@id(\"demo.app.main\")\nfn main() -> i64\n{\n    score(4)\n}\n"),
        ("core", "module demo.core;\n\n@id(\"demo.score\")\nfn score(limit: i64) -> i64\n{\n    let word = \"abc\";\n    let mut v = vec_with_capacity<i64>(8usize);\n    for i in 0..limit {\n        if word.contains(\"b\") && !word.is_empty() { v.push(i); }\n    }\n    i64_from_usize(v.len())\n}\n"),
        ("tests", "module demo.tests;\n\n@id(\"demo.tests.main\")\nfn main() -> i64\n{\n    0\n}\n"),
    ] {
        std::fs::write(directory.join(format!("src/{name}.spx")), source).unwrap();
    }
    let cli = |command: &str, target: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg(command)
            .arg(directory.join(target))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    cli("fmt", "semaprax.toml");
    let core = std::fs::read_to_string(directory.join("src/core.spx")).unwrap();
    assert!(core.contains("v = vec_push<i64>(v, i);"), "{core}");
    cli("check", ".");
    assert_eq!(cli("run", "."), "4");
    directory.close().unwrap();
}
