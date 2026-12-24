//! `v[i]`, `v[i] = x` and `[a, b]`: parse-level spellings of the `vec_*` forms.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse, verify};

const LISTS: &str = r#"module test.lists;

@id("lists.primes")
fn primes() -> Vec<i64>
{
    [2, 3, 5]
}

@id("lists.pick")
fn pick(wide: bool) -> Vec<usize>
{
    if wide {
        return [7usize, 8usize];
    }
    if wide { [1usize] } else { [] }
}

@id("lists.sum")
fn sum(values: borrow Vec<i64>) -> i64
    requires vec_len<i64>(values) > 0usize && values[0] > 0
{
    let mut total = 0;
    for i in 0usize..vec_len<i64>(values) {
        total += values[i];
    }
    total
}

@id("lists.first")
fn first<T>(values: own Vec<T>) -> T
{
    values[0]
}

@id("main")
fn main() -> i64
{
    let made = primes();
    let mut grid = [-1, 20, 30];
    grid[0] = made[2] + 5;
    let last = vec_len<i64>(grid) - 1usize;
    grid[last] = 0;
    let half: Vec<f64> = [0.5, 1.5,];
    let empty: Vec<i64> = [];
    let names: Vec<string> = ["ab", "c"];
    let name = names[0];
    let sizes = pick(false);
    let wide = pick(true);
    let bytes = [1u8, 2u8];
    let view = array_as_slice(bytes);
    let copy = grid;
    let letters = if half[1] == 1.5 { str_len_bytes(name) } else { 0 };
    let counts = i64_from_usize(vec_len<i64>(empty) + vec_len<usize>(sizes) + wide[1] + byte_len(view));
    sum(copy) + letters + counts + first<i64>(copy) - 10
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("lists.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn body(statements: &str) -> String {
    format!("module test.l;\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n")
}

fn refusal(source: &str) -> Diagnostic {
    match parse(source, Path::new("lists.spx")) {
        Err(diagnostic) => diagnostic,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted:\n{source}")),
    }
}

fn run(source: &str, name: &str, native: bool) -> (bool, String) {
    let output = crate::probes::run_cli(source, name, native);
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

/// The accepted spelling, its canonical text and the parse of that text are one
/// program.
fn assert_explicit(source: &str, explicit: &[&str]) {
    let written = program(source);
    let errors = verify::verify(&written);
    assert!(errors.is_empty(), "{errors:?}\n{source}");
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
}

#[test]
fn list_syntax_is_the_explicit_form() {
    assert_explicit(
        LISTS,
        &[
            "vec_of<i64>(2, 3, 5)",
            "vec_of<usize>(7usize, 8usize)",
            "vec_of<usize>()",
            "vec_get<i64>(values, 0usize) > 0",
            "vec_get<i64>(values, i)",
            "vec_get<T>(values, 0usize)",
            "vec_of<i64>(-1, 20, 30)",
            "grid = vec_set<i64>(grid, 0usize, vec_get<i64>(made, 2usize) + 5);",
            "grid = vec_set<i64>(grid, last, 0);",
            "let half: Vec<f64> = vec_of<f64>(0.5, 1.5);",
            "let empty: Vec<i64> = vec_of<i64>();",
            "vec_of<string>(\"ab\", \"c\")",
            "vec_str_at(names, 0usize)",
            "[1u8, 2u8]",
        ],
    );
}

#[test]
fn list_syntax_runs_on_the_interpreter_and_native_c() {
    // sum 10 + 20 + 0, letters 2, counts 0 + 0 + 8 + 2, first 10, less 10.
    assert_eq!(run(LISTS, "lists", false), (true, "42".to_owned()));
    if command_available("clang") {
        assert_eq!(run(LISTS, "lists", true), (true, "42".to_owned()));
    }
}

/// Out-of-range access fails with the status of the function it spells.
#[test]
fn list_syntax_fails_exactly_like_the_functions() {
    for (short, explicit) in [
        ("v[2]", "vec_get<i64>(v, 2usize)"),
        ("v[n]", "vec_get<i64>(v, n)"),
    ] {
        let source = |read: &str| {
            body(&format!(
                "    let v = vec_of<i64>(1, 2);\n    let n = 18446744073709551615usize;\n    {read}"
            ))
        };
        let write = |write: &str| {
            body(&format!(
                "    let mut v = vec_of<i64>(1, 2);\n    let n = 2usize;\n    {write}\n    0"
            ))
        };
        let set = short.replace(']', "] = 5;");
        let index = explicit.trim_start_matches("vec_get<i64>(");
        let set_explicit = format!("v = vec_set<i64>({}, 5);", index.trim_end_matches(')'));
        for native in [false, true] {
            if native && !command_available("clang") {
                continue;
            }
            for (left, right) in [
                (source(short), source(explicit)),
                (write(&set), write(&set_explicit)),
            ] {
                let left = run(&left, "lists-short", native);
                let right = run(&right, "lists-explicit", native);
                assert!(!left.0, "{left:?}");
                assert!(left.1.contains("semaprax.vec.v1"), "{left:?}");
                assert_eq!(
                    crate::probes::failure_meaning(&left.1),
                    crate::probes::failure_meaning(&right.1)
                );
                if !native {
                    assert!(left.1.contains("fault: v["), "{left:?}");
                    assert!(right.1.contains("fault: vec_"), "{right:?}");
                }
            }
        }
    }
}

/// A literal that starts with a `u8` stays the byte array it always was, and an
/// empty one becomes a list only where a `Vec` is declared.
#[test]
fn byte_arrays_keep_their_meaning() {
    let source = body(
        "    let pair = [1u8, 2u8];\n    let none = [];\n    let fill = [0u8; 3];\n    let a = array_as_slice(pair);\n    let b = array_as_slice(none);\n    let c = array_as_slice(fill);\n    i64_from_usize(byte_len(a) + byte_len(b) + byte_len(c))",
    );
    assert_explicit(
        &source,
        &["let pair = [1u8, 2u8];", "let none = [];", "[0u8; 3]"],
    );
    assert_eq!(run(&source, "lists-bytes", false), (true, "5".to_owned()));
    let declared = body("    let list: Vec<u8> = [1u8, 2u8];\n    0");
    assert!(!refusal(&declared).code.is_empty());
    let mixed = refusal(&body("    let list = [1u8, 2];\n    0"));
    assert_eq!(mixed.code, "SPX-T262");
}

#[test]
fn a_name_is_a_list_only_in_its_scope() {
    let source = body(
        "    let a = if 1 == 1 { let s = [4, 5]; s[1] } else { 0 };\n    let twice = fn(s: i64) -> i64 { s + s };\n    let s = vec_push<i64>(vec_with_capacity<i64>(1usize), 3);\n    a + twice(s[0])",
    );
    assert_explicit(
        &source,
        &["vec_get<i64>(s, 1usize)", "vec_get<i64>(s, 0usize)"],
    );
    assert_eq!(run(&source, "lists-scope", false), (true, "11".to_owned()));
    let closed = refusal(&body(
        "    let a = if 1 == 1 { let s = [4, 5]; s[1] } else { 0 };\n    let s = 4;\n    s[0]",
    ));
    assert_eq!(closed.code, "SPX-P106");
}

#[test]
fn undeclared_element_types_are_refused_with_the_fix() {
    for (statements, code, fix) in [
        (
            "    let v = [1.5, 2.5];\n    0",
            "SPX-T262",
            "`let items: Vec<f64> = [1.5, 2.5];`",
        ),
        (
            "    let x = 1;\n    let v = [x, 2];\n    0",
            "SPX-T262",
            "vec_of<f64>",
        ),
        (
            "    let v = [\"a\", 1];\n    0",
            "SPX-T262",
            "a declared element type",
        ),
        ("    let v = [1; 3];\n    0", "SPX-T262", "`Vec`"),
        (
            "    let n = 1;\n    n[0]",
            "SPX-P106",
            "`let name: Vec<T> = …;`",
        ),
        ("    [1, 2][0]", "SPX-P106", "reads a named `Vec<T>`"),
        (
            "    let mut v = [1, 2];\n    v[0] += 1;\n    0",
            "SPX-P106",
            "`let next = v[index] + value; v[index] = next;`",
        ),
        (
            "    let mut v = vec_of<string>(\"a\");\n    v[0] = \"b\";\n    0",
            "SPX-P106",
            "vec_replace<string>(v, index, value)",
        ),
        (
            "    let v = vec_of<Bytes>(bytes_zeroed(1usize));\n    let b = v[0];\n    0",
            "SPX-P106",
            "vec_clone_at<Bytes>(v, index)",
        ),
        (
            "    let mut n = 1;\n    n[0] = 2;\n    0",
            "SPX-P106",
            "`let name: Vec<T> = …;`",
        ),
    ] {
        let diagnostic = refusal(&body(statements));
        assert_eq!(diagnostic.code, code, "{statements}: {diagnostic}");
        let help = diagnostic.help.clone().unwrap_or_default();
        assert!(help.contains(fix), "{statements}: {diagnostic}");
    }
    let stray = refusal(&body("    let v = [1];\n    v];\n    0"));
    assert_eq!(stray.code, "SPX-P106");
    let contract = refusal(
        "module test.l;\n@id(\"f\")\nfn f(a: i64) -> i64\n    requires vec_len<i64>([1, 2]) == 2usize\n{\n    a\n}\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n",
    );
    assert_eq!(contract.code, "SPX-T262");
}

/// Elements that are all texts make a `Vec<string>`; a view is copied.
#[test]
fn a_list_of_texts_needs_no_declared_type() {
    let source = body(
        "    let words = [\"tea\", \"of\"];\n    let w = words[1];\n    let more = [w, \"xyz\", words[0], string_from_i64(12)];\n    let mut size = 0;\n    for one in more { size += string_len(one); }\n    size",
    );
    assert_explicit(
        &source,
        &[
            "vec_of<string>(\"tea\", \"of\")",
            "vec_of<string>(string_from_str(w), \"xyz\", string_from_str(vec_str_at(words, 0usize)), string_from_i64(12))",
        ],
    );
    assert_eq!(run(&source, "lists-text", false), (true, "10".to_owned()));
}

/// A map call without type arguments reads a `Map<string, i64>`, also where the
/// map has no name that declares it, so a `usize` beside the value is widened.
#[test]
fn a_value_of_an_unnamed_map_compares_with_a_usize() {
    let source = "module test.held;\n@id(\"t.held\")\nrecord Held { @id(\"t.held.counts\") counts: Map<string, i64>, }\n@id(\"main\")\nfn main() -> i64\n{\n    let m: Map<string, i64> = map_new<string, i64>(4usize);\n    let h = Held { counts: map_set<string, i64>(m, \"a\", 3) };\n    let n: usize = 3usize;\n    if map_value_at(h.counts, 0usize) == n { 7 } else { 0 }\n}\n";
    assert_explicit(
        source,
        &["map_value_at(h.counts, 0usize) == i64_from_usize(n)"],
    );
    assert_eq!(run(source, "lists-held", false), (true, "7".to_owned()));
}

/// The annotation a literal relies on admits every Copy scalar.
#[test]
fn a_declared_list_takes_every_scalar_element() {
    for (ty, items, check) in [
        ("i64", "4, -5", "v[1] == -5"),
        ("i32", "4i32, 5i32", "v[1] == 5i32"),
        ("usize", "4usize, 5usize", "v[1] == 5usize"),
        ("f64", "0.5, 1.5", "v[1] == 1.5"),
        ("f32", "0.5f32, 1.5f32", "v[1] == 1.5f32"),
        ("char", "'a', 'b'", "v[1] == 'b'"),
        ("bool", "false, true", "v[1]"),
    ] {
        let source = body(&format!(
            "    let v: Vec<{ty}> = [{items}];\n    if {check} {{ 7 }} else {{ 0 }}"
        ));
        assert_explicit(
            &source,
            &[&format!("let v: Vec<{ty}> = vec_of<{ty}>({items});")],
        );
        assert_eq!(run(&source, "lists-scalar", false), (true, "7".to_owned()));
    }
    let bytes = body("    let v: Vec<u8> = vec_of<u8>(1u8, 9u8);\n    i64_from_u8(v[1])");
    assert_explicit(&bytes, &["vec_get<u8>(v, 1usize)"]);
    assert_eq!(run(&bytes, "lists-u8", false), (true, "9".to_owned()));
    let array = refusal(&body("    let v: [u8; 2] = [1, 2];\n    0"));
    assert_eq!(array.code, "SPX-T262");
}

/// An index computed in `i64` is converted by the checked function: a value
/// below zero is its failure, and one past the end is the failure of the read.
#[test]
fn an_i64_index_is_converted_and_checked() {
    let source = body(
        "    let mut v: Vec<i64> = [3, 1, 2];
    let grid: Vec<Vec<i64>> = [[1, 2], [3, 4]];
    let names: Vec<string> = [\"ab\", \"cde\"];
    let n = i64_from_usize(vec_len<i64>(v));
    for i in 0..n {
        for j in 0..n - 1 - i {
            if v[j] > v[j + 1] {
                let kept = v[j];
                v[j] = v[j + 1];
                v[j + 1] = kept;
            }
        }
    }
    let mut at = 0;
    while at < v.len() { at += 1; }
    let one = 1;
    let half = 1usize;
    v[at - 1] * 1000 + grid[one][one - 1] * 100 + str_len_bytes(names[one]) * 10 + v[half + one - 1]",
    );
    assert_explicit(
        &source,
        &[
            "vec_get<i64>(v, usize_from_i64(j + 1))",
            "usize_from_i64(j)",
            "vec_get<i64>(v, usize_from_i64(at - 1))",
            "vec_cell<Vec<i64>>(grid, usize_from_i64(one), usize_from_i64(one - 1))",
            "vec_str_at(names, usize_from_i64(one))",
            "vec_get<i64>(v, usize_from_i64(i64_from_usize(half) + one - 1))",
        ],
    );
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        assert_eq!(run(&source, "lists-i64", native), (true, "3332".to_owned()));
        for (index, domain) in [
            ("i - 3", "semaprax.convert.v1"),
            ("i + 3", "semaprax.vec.v1"),
        ] {
            for write in [format!("v[{index}]"), format!("v[{index}] = 1; 0")] {
                let failing = body(&format!(
                    "    let mut v: Vec<i64> = [3, 1];\n    let i = 1;\n    {write}"
                ));
                let (passed, error) = run(&failing, "lists-i64-fails", native);
                assert!(!passed && error.contains(domain), "{write}: {error}");
            }
        }
    }
    // The value of a map has the type its map declares.
    let map = |value: &str, one: &str| {
        body(&format!(
            "    let mut m: Map<string, {value}> = map_new<string, {value}>(4usize);\n    m.insert(\"a\", {one});\n    let v: Vec<i64> = [3, 7];\n    let n = map_get_or(m, \"a\", {one});\n    let mut t = v[n];\n    for (k, at) in m {{\n        t += v[at];\n    }}\n    t"
        ))
    };
    let counted = map("usize", "1usize");
    assert_explicit(&counted, &["vec_get<i64>(v, n)", "vec_get<i64>(v, at)"]);
    assert_eq!(
        run(&counted, "lists-usize-map", false),
        (true, "14".to_owned())
    );
    let summed = map("i64", "1");
    assert_explicit(&summed, &["usize_from_i64(n)", "usize_from_i64(at)"]);
    assert_eq!(
        run(&summed, "lists-i64-map", false),
        (true, "14".to_owned())
    );
    // Only an index is converted: a declared `usize` asks for the conversion.
    for (statements, code) in [
        ("    let i = 1;\n    let k: usize = i;\n    0", "SPX-T232"),
        ("    let v = [1];\n    let i = 1i32;\n    v[i]", "SPX-T205"),
    ] {
        let found = refusal(&body(statements));
        assert_eq!(found.code, code, "{found}");
    }
    let found = refusal(&body("    let i = 1;\n    let k: usize = i;\n    0"));
    assert!(found.help.unwrap().contains("`usize_from_i64(i)`"));
}

/// The normalized form keeps every type and ownership rule of the functions.
#[test]
fn the_functions_rules_still_apply() {
    for (short, explicit) in [
        (
            "    let v = [1, 2];\n    v[-1]",
            "    let v = vec_of<i64>(1, 2);\n    vec_get<i64>(v, -1)",
        ),
        (
            "    let v = [1, true];\n    0",
            "    let v = vec_of<i64>(1, true);\n    0",
        ),
        (
            "    let v: Vec<usize> = [1, 2];\n    0",
            "    let v: Vec<usize> = vec_of<usize>(1, 2);\n    0",
        ),
        (
            "    let v = [1, 2];\n    v[0] = 3;\n    0",
            "    let v = vec_of<i64>(1, 2);\n    v = vec_set<i64>(v, 0usize, 3);\n    0",
        ),
        (
            "    let v = [1, 2];\n    let w = v;\n    v[0]",
            "    let v = vec_of<i64>(1, 2);\n    let w = v;\n    vec_get<i64>(v, 0usize)",
        ),
    ] {
        let short = refusal(&body(short));
        let explicit = refusal(&body(explicit));
        assert_eq!(short.code, explicit.code, "{short}\n{explicit}");
        assert_eq!(short.message, explicit.message);
    }
}
