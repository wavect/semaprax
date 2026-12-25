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
        // A loan of a row is one of the checks behind the verifier.
        Ok(program) => verify::verify(&program)
            .into_iter()
            .chain(
                semaprax::check(source, "lists.spx")
                    .err()
                    .into_iter()
                    .flatten(),
            )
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
            "    let v = [1.5, 2];\n    0",
            "SPX-T262",
            "`let items: Vec<f64> = [1.5, 2.5];`",
        ),
        (
            "    let v = [1.5, true];\n    0",
            "SPX-T262",
            "vec_of<f64>",
        ),
        (
            "    let v = [\"a\", 1];\n    0",
            "SPX-T262",
            "a declared element type",
        ),
        ("    let v = [(1, 2); 3];\n    0", "SPX-T262", "Vec<Row>"),
        (
            "    let n = 1;\n    n[0]",
            "SPX-P106",
            "`let name: Vec<T> = …;`",
        ),
        ("    [1, 2][0]", "SPX-P106", "reads a named `Vec<T>`"),
        (
            "    let mut v = [1usize, 2usize];\n    v[vec_len<usize>(v) - 1usize] += 1usize;\n    0",
            "SPX-P106",
            "`let at = …; v[at] = v[at] + value;`",
        ),
        (
            "    let mut v = vec_of<string>(\"a\");\n    v[0] -= \"b\";\n    0",
            "SPX-P106",
            "`v[index] += text;`",
        ),
        (
            "    let v = vec_of<Bytes>(bytes_zeroed(1usize));\n    let b = v[0];\n    0",
            "SPX-P106",
            "`chunks[index].data`",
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

const ROWS: &str = r#"module test.rows;

@id("rows.sale")
record Sale { @id("rows.name") name: string, @id("rows.raw") raw: Bytes, @id("rows.n") n: i64, @id("rows.w") w: f64 }

@id("rows.first")
fn first(rows: borrow Vec<Sale>) -> i64
    requires rows[0].n > 0
{
    rows[0].n
}

@id("main")
fn main() -> i64
{
    let mut rows: Vec<Sale> = vec_with_capacity<Sale>(4usize);
    rows.push(Sale { name: "ab", raw: bytes_zeroed(3usize), n: 3, w: 1.5 });
    rows.push(Sale { name: "cde", raw: bytes_zeroed(5usize), n: 4, w: 2.5 });
    let mut total = 0;
    for i in 0..2 {
        total += rows[i].n;
        if rows[i].name == "cde" {
            total += 10;
        }
    }
    let kept: string = rows[1].name;
    let view = rows[0].name;
    let joined = view + "-" + kept;
    let raw = rows[1].raw;
    println(rows[1].name);
    println(string_format("{} {} {:.1}", rows[0].name, rows[1].n, rows[1].w));
    total += first(rows) + string_len(joined) + string_len(rows[1].name) + i64_from_usize(byte_len(raw));
    println(string_from_i64(total));
    0
}
"#;

/// `rows[i].field` is the read of one field that `vec_field` spells.
#[test]
fn a_field_of_an_indexed_row_is_the_explicit_read() {
    assert_explicit(
        ROWS,
        &[
            "vec_field<Sale>(rows, 0usize, \"n\") > 0",
            "vec_field<Sale>(rows, usize_from_i64(i), \"n\")",
            "vec_field<Sale>(rows, usize_from_i64(i), \"name\") == str\"cde\"",
            "let kept: string = string_from_str(vec_field<Sale>(rows, 1usize, \"name\"));",
            "let view = vec_field<Sale>(rows, 0usize, \"name\");",
            "let raw = vec_field<Sale>(rows, 1usize, \"raw\");",
        ],
    );
    // 3 + 4 + 10, first 3, "ab-cde" 6, "cde" 3, five bytes.
    let printed = "cde\nab 4 2.5\n34";
    assert_eq!(run(ROWS, "rows", false), (true, printed.to_owned()));
    if command_available("clang") {
        assert_eq!(run(ROWS, "rows", true), (true, printed.to_owned()));
    }
    // A record of Copy scalars is read as before.
    let copied = ROWS.replace(
        "@id(\"rows.name\") name: string, @id(\"rows.raw\") raw: Bytes, ",
        "",
    );
    let copied = &copied[..copied.find("@id(\"main\")").unwrap()];
    let copied = format!("{copied}@id(\"main\")\nfn main() -> i64\n{{\n    0\n}}\n");
    assert_explicit(&copied, &["vec_get<Sale>(rows, 0usize).n"]);
}

/// The read lends the rows: nothing takes or changes them while the index runs
/// or while a view of a text is used.
#[test]
fn a_field_of_an_indexed_row_lends_the_rows() {
    let source = |statements: &str| {
        format!(
            "module test.lent;\n@id(\"sale\")\nrecord Sale {{ name: string, n: i64 }}\n\
             @id(\"take\")\nfn take(rows: own Vec<Sale>) -> usize\n{{\n    0usize\n}}\n\
             @id(\"main\")\nfn main() -> i64\n{{\n    \
             let mut rows: Vec<Sale> = vec_with_capacity<Sale>(4usize);\n    \
             rows.push(Sale {{ name: \"a\", n: 1 }});\n    \
             let words: Vec<string> = [\"a\"];\n    {statements}\n}}\n"
        )
    };
    for (written, explicit) in [
        (
            "rows[take(rows)].n",
            "vec_field<Sale>(rows, take(rows), \"n\")",
        ),
        (
            "if rows[0].name == words[take(rows)] { 1 } else { 0 }",
            "if vec_field<Sale>(rows, 0usize, \"name\") == vec_str_at(words, take(rows)) { 1 } else { 0 }",
        ),
        (
            "let view = rows[0].name; let gone = take(rows); string_len(view)",
            "let view = vec_field<Sale>(rows, 0usize, \"name\"); let gone = take(rows); str_len_bytes(view)",
        ),
        (
            "let view = rows[0].name; rows.push(Sale { name: \"b\", n: 2 }); string_len(view)",
            "let view = vec_field<Sale>(rows, 0usize, \"name\"); rows.push(Sale { name: \"b\", n: 2 }); str_len_bytes(view)",
        ),
    ] {
        let (short, long) = (refusal(&source(written)), refusal(&source(explicit)));
        assert!(
            matches!(short.code, "SPX-T265" | "SPX-H006"),
            "{written}: {short}"
        );
        assert_eq!((short.code, short.message), (long.code, long.message));
    }
    for (statements, code, fix) in [
        ("rows[0].count", "SPX-T281", "the fields name, n"),
        (
            "rows[0].name = \"b\"; 0",
            "SPX-P106",
            "`rows = vec_replace<Sale>(rows, index, Sale { … });`",
        ),
    ] {
        let found = refusal(&source(statements));
        assert_eq!(found.code, code, "{statements}: {found}");
        assert!(found.help.unwrap_or_default().contains(fix), "{statements}");
    }
    // A row with a name is a copy, which a later write leaves as it is.
    let copied = source("let row = rows[0]; rows[0].n = 5; row.n * 10 + rows[0].n");
    for native in [false, true] {
        if !native || command_available("clang") {
            assert_eq!(run(&copied, "row-copy", native), (true, "15".to_owned()));
        }
    }
}

const LOOP_LISTS: &str = r#"module test.loop_lists;

@id("l.pairs")
fn pairs(limit: i64) -> i64
{
    let mut total = 0;
    for i in 0..5 {
        let v: Vec<i64> = [i, i + 1];
        if i == 1 { continue; }
        if i == limit { break; }
        total += v[0] + v[1] + i64_from_usize(vec_len<i64>(v));
    }
    total
}

@id("l.early")
fn early(limit: i64) -> i64
{
    let mut i = 0;
    while i < 5 {
        let names: Vec<string> = ["a", string_from_i64(i)];
        if i == limit { return i64_from_usize(vec_len<string>(names)) + i; }
        i += 1;
    }
    0 - 1
}

@id("l.filled")
fn filled() -> i64
{
    let mut total = 0;
    for i in 0..3 {
        let mut row: Vec<i64> = [];
        row.push(i);
        row.push(i * 2);
        total += row[1] + i64_from_usize(vec_len<i64>(row));
    }
    total
}

@id("app.main")
fn main() -> i64
{
    pairs(3) * 10000 + early(2) * 100 + filled() + early(9)
}
"#;

/// A loop body may build a list. Each iteration owns its list and settles it at
/// the end of the iteration and at `continue`, `break` and `return`, exactly as
/// it settles a list that a called function returned there. Until now the
/// literal was `SPX-T283` and a program had to move it into a helper.
#[test]
fn a_loop_body_builds_a_list_on_every_engine() {
    // pairs 3 + 7, early 2 + 2, filled 2 + 4 + 6, early without a hit -1.
    assert_eq!(
        run(LOOP_LISTS, "loop-lists", false),
        (true, "100411".to_owned())
    );
    if command_available("clang") {
        assert_eq!(
            run(LOOP_LISTS, "loop-lists", true),
            (true, "100411".to_owned())
        );
    }
    if command_available("node") {
        let web = crate::probes::verify_web(&program(LOOP_LISTS), &["100411"]);
        assert!(
            web.status.success(),
            "{}",
            String::from_utf8_lossy(&web.stderr)
        );
    }
}

const EXIT_PUSHES: &str = r#"module test.exit_pushes;

@id("e.pick")
fn pick(i: i64) -> Option<i64>
{
    if i == 3 { None } else { Some(i + 1) }
}

@id("e.skips")
fn skips() -> i64
{
    let mut s: Vec<i64> = [0];
    let w = "xy";
    let mut count = 0;
    for i in 0..6 {
        let n = match pick(i) { Some(n) => n, None => { continue; }, };
        s.push(n);
        count += 1;
    }
    s[count] * 10 + count + string_len(w)
}

@id("e.stops")
fn stops() -> i64
{
    let mut s: Vec<i64> = [0];
    let w = "xy";
    let mut count = 0;
    for i in 0..6 {
        let n = match pick(i) { Some(n) => n, None => { break; }, };
        s.push(n);
        count += 1;
    }
    s[count] * 10 + count + string_len(w)
}

@id("e.leaves")
fn leaves(text: string) -> i64
{
    let mut s: Vec<i64> = [0];
    let words = text.split(" ");
    for word in words {
        let n = match string_to_i64(word) { Some(n) => n, None => { return 500 + s[0]; }, };
        s[0] = s[0] + n;
    }
    s[0]
}

@id("e.reads")
fn reads() -> i64
{
    let mut s: Vec<i64> = [0];
    let mut i = 0;
    while i < 3 {
        i += 1;
        match string_to_i64("4") { Some(n) => { s.push(n + i); }, None => { return 9; }, }
    }
    s[1] + s[3]
}

@id("app.main")
fn main() -> i64
{
    skips() + stops() * 100 + leaves("3 4") * 10000 + leaves("3 x 4") * 100000 + reads() * 100000000
}
"#;

/// `let n = match … { Some(n) => n, None => { continue; }, };` moves the rest
/// of the block into the arm that goes on, as a discarded `match`. The plan's
/// list of vector updates skipped that statement, so `s.push(n)` behind it
/// was planned as a new owner behind every later one and resolution stopped
/// with `SPX-H006`.
#[test]
fn a_list_grows_behind_a_leaving_match_arm_on_every_engine() {
    // skips 67, stops 35, leaves 7 and 503, reads 12.
    let value = "1250373567";
    assert_eq!(
        run(EXIT_PUSHES, "exit-pushes", false),
        (true, value.to_owned())
    );
    if command_available("clang") {
        assert_eq!(
            run(EXIT_PUSHES, "exit-pushes", true),
            (true, value.to_owned())
        );
    }
    if command_available("node") {
        let web = crate::probes::verify_web(&program(EXIT_PUSHES), &[value]);
        assert!(
            web.status.success(),
            "{}",
            String::from_utf8_lossy(&web.stderr)
        );
    }
}

const DAYS: &str = r#"module test.days;

permit { process.stdout.write }

@id("days.sale")
record Sale { @id("days.sale.name") name: string, @id("days.sale.n") n: i64 }

@id("days.day")
record Day { @id("days.day.sales") sales: Vec<Sale>, @id("days.day.hours") hours: Vec<i64> }

@id("days.week")
record Week { @id("days.week.first") first: Day }

@id("days.opened")
fn opened(day: borrow Day) -> i64
    requires vec_len<i64>(day.hours) > 0usize && day.hours[0] > 0
{
    day.hours[0]
}

@id("main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut rows: Vec<Sale> = vec_with_capacity<Sale>(4usize);
    rows.push(Sale { name: "pear", n: 3 });
    rows.push(Sale { name: "fig", n: 4 });
    let day = Day { sales: rows, hours: [8, 9] };
    let mut total = opened(day);
    for i in 0..2 {
        total += day.sales[i].n;
        if day.sales[i].name == "fig" {
            total += day.hours[i];
        }
    }
    println(day.sales[0].name);
    let week = Week { first: day };
    total += week.first.sales[1].n;
    println(string_from_i64(total));
    0
}
"#;

/// A vector in a field is indexed as a named one is.
#[test]
fn a_vector_in_a_record_field_is_indexed() {
    assert_explicit(
        DAYS,
        &[
            "vec_get<i64>(day.hours, 0usize) > 0",
            "vec_field<Sale>(day.sales, usize_from_i64(i), \"n\")",
            "vec_field<Sale>(day.sales, usize_from_i64(i), \"name\") == str\"fig\"",
            "vec_get<i64>(day.hours, usize_from_i64(i))",
            "vec_field<Sale>(week.first.sales, 1usize, \"n\")",
        ],
    );
    // 8 opened, 3 + 4, 9 hours, 4.
    let printed = "pear\n28";
    assert_eq!(run(DAYS, "days", false), (true, printed.to_owned()));
    if command_available("clang") {
        assert_eq!(run(DAYS, "days", true), (true, printed.to_owned()));
    }
}

/// `fmt` of a Project knows the records of its other files: the short spelling
/// prints the committed explicit reads, which need no other file.
#[test]
fn a_row_of_an_imported_record_prints_the_explicit_read() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for (project, file, explicit, short) in [
        (
            "shiftsim-typed-record-successor",
            "schedule",
            "vec_field<Worker>(workers, index, \"free_at\")",
            "workers[index].free_at",
        ),
        (
            "catalog-scoped-record-successor",
            "order",
            "vec_field<InputItem>(items, index - 1usize, \"id\")",
            "items[index - 1usize].id",
        ),
    ] {
        let source = |name: &str| {
            std::fs::read_to_string(root.join(project).join(format!("src/{name}.spx"))).unwrap()
        };
        let (model, request, committed) = (source("model"), source("request"), source(file));
        let written = committed.replace(explicit, short);
        assert_ne!(written, committed);
        let records = semaprax::ProjectRecords::of([model.as_str(), &request, &written]);
        assert_eq!(
            semaprax::formatted_among(&written, "row.spx", &records).unwrap(),
            committed
        );
        // Alone, the file does not say that the rows own a text.
        assert_ne!(
            semaprax::formatted_in_project(&written, "row.spx").unwrap(),
            committed
        );
    }
}

const WRITES: &str = r#"module test.writes;

@id("w.sale")
record Sale { @id("w.sale.name") name: string, @id("w.sale.n") n: i64 }

@id("w.point")
record Point { @id("w.point.x") x: i64, @id("w.point.y") y: f64 }

@id("w.next")
fn next(at: i64) -> i64
{
    at + 1
}

@id("main")
fn main() -> i64
{
    let mut rows: Vec<Sale> = vec_with_capacity<Sale>(4usize);
    rows.push(Sale { name: "a", n: 1 });
    rows.push(Sale { name: "b", n: 2 });
    let mut points: Vec<Point> = [Point { x: 1, y: 0.5 }, Point { x: 2, y: 1.5 }];
    let mut v: Vec<i64> = [1, 2, 3];
    for i in 0..2 {
        rows[i].n += 10;
        points[i].x = points[i].x * rows[i].n;
        v[i + 1] += v[i];
    }
    rows[0].n = 5;
    rows[next(0)].n -= 1;
    if v[2] == 6 { rows[0].n = rows[1].n + rows[0].n; }
    rows[0].n * 1000 + points[0].x + points[1].x + v[2]
}
"#;

/// A write to a field of a row, and `op=` on an element, are the updates.
#[test]
fn a_field_of_a_row_is_written_by_the_explicit_update() {
    assert_explicit(
        WRITES,
        &[
            "= vec_field<Sale>(rows, usize_from_i64(i), \"n\") + 10;",
            "rows = vec_update_field<Sale>(rows, usize_from_i64(i), _if",
            "= vec_get<Point>(points, usize_from_i64(i)) with {",
            "points = vec_set<Point>(points, usize_from_i64(i), _if",
            "= vec_get<i64>(v, usize_from_i64(i + 1)) + vec_get<i64>(v, usize_from_i64(i));",
            "rows = vec_update_field<Sale>(rows, 0usize, 5, \"n\");",
            "= next(0);",
        ],
    );
    // rows 11, 12; points 11, 24; v 1, 3, 6; rows 5, 11; then 16.
    let printed = "16041";
    assert_eq!(run(WRITES, "writes", false), (true, printed.to_owned()));
    if command_available("clang") {
        assert_eq!(run(WRITES, "writes", true), (true, printed.to_owned()));
    }
    let short = semaprax::formatted(WRITES, "writes.spx").unwrap();
    assert!(short.contains("rows[i].n += 10;"), "{short}");
    assert_eq!(semaprax::formatted(&short, "writes.spx").unwrap(), short);
}

/// `names[i] = x;` and `names[i] += x;` replace a text of a `Vec<string>`.
/// `rows[i] = rows[j];` takes the vector after its element is read, as the same
/// write of a scalar element does.
#[test]
fn a_copy_row_written_by_index_may_read_its_vector() {
    let source = "module test.rows;\n@id(\"pt\")\nrecord Pt { @id(\"pt.x\") x: i64, @id(\"pt.y\") y: i64, }\n@id(\"main\")\nfn main() -> i64\n{\n    let mut v = [Pt { x: 1, y: 2 }, Pt { x: 3, y: 4 }];\n    v[0] = v[1];\n    for at in 0..2 { v[at] = Pt { x: v[1 - at].y, y: v[at].x + at }; }\n    v[0].x * 1000 + v[0].y * 100 + v[1].x * 10 + v[1].y\n}\n";
    assert_eq!(run(source, "copy-rows", false), (true, "4334".to_owned()));
    if command_available("clang") {
        assert_eq!(run(source, "copy-rows", true), (true, "4334".to_owned()));
    }
    if command_available("node") {
        let web = crate::probes::verify_web(&program(source), &["4334"]);
        assert!(
            web.status.success(),
            "{}",
            String::from_utf8_lossy(&web.stderr)
        );
    }
}

#[test]
fn a_text_of_a_vector_is_replaced_by_index() {
    let source = body(
        "    let mut names: Vec<string> = [\"a\", \"bc\", \"d\"];
    for i in 0..2 { names[i] += \"!\"; names[i + 1] = names[i] + \"-\"; }
    names[0] = \"xyz\";
    println(names[0]);
    println(names[1]);
    println(names[2]);
    0",
    );
    assert_explicit(
        &source,
        &[
            "= string_concat(string_from_str(vec_str_at(names, usize_from_i64(i))), \"!\");",
            "names = vec_replace<string>(names, usize_from_i64(i), _if",
            "names = vec_replace<string>(names, 0usize, \"xyz\");",
        ],
    );
    let printed = "xyz\na!-!\na!-!-";
    assert_eq!(run(&source, "texts", false), (true, printed.to_owned()));
    if command_available("clang") {
        assert_eq!(run(&source, "texts", true), (true, printed.to_owned()));
    }
    let short = semaprax::formatted(&source, "texts.spx").unwrap();
    assert_eq!(semaprax::formatted(&short, "texts.spx").unwrap(), short);
}

/// A text in a field's vector is read as a copy; the vector is not written.
#[test]
fn a_text_of_a_vector_in_a_field_is_a_copy() {
    let source = |statements: &str| {
        format!(
            "module test.names;\n@id(\"day\")\nrecord Day {{ @id(\"day.names\") names: Vec<string>, @id(\"day.hours\") hours: Vec<i64> }}\n@id(\"main\")\nfn main() -> i64\n{{\n    let mut day = Day {{ names: [\"ab\", \"cde\"], hours: [1] }};\n    {statements}\n}}\n"
        )
    };
    let read = source(
        "let mut size = 0;\n    for i in 0..2 { if day.names[i] == \"cde\" { size += 10; } size += string_len(day.names[i]); }\n    let first: string = day.names[0];\n    size + string_len(first)",
    );
    assert_explicit(
        &read,
        &[
            "vec_string_at(day.names, usize_from_i64(i)) == \"cde\"",
            "let first: string = vec_string_at(day.names, 0usize);",
        ],
    );
    assert_eq!(run(&read, "names", false), (true, "17".to_owned()));
    if command_available("clang") {
        assert_eq!(run(&read, "names", true), (true, "17".to_owned()));
    }
    // The record of a plain `let` does not change; that of a `let mut` does
    // (`printing_web/field_changes.rs`).
    let fixed = source("day.hours[0] = 2; 0").replace("let mut day", "let day");
    let written = refusal(&fixed);
    assert_eq!(written.code, "SPX-P106");
    assert!(written
        .help
        .unwrap()
        .contains("`let mut hours: Vec<T> = …;`"));
}

const SORTED_TEXTS: &str = r#"module test.sorted_texts;

@id("app.main")
fn main() -> i64
{
    let names: Vec<string> = ["pear", "fig", "apple"];
    let sorted = vec_sort<string>(names);
    let more: Vec<string> = ["b", "a"];
    let other = vec_sort(more);
    let first = sorted[0];
    let last = sorted[2];
    let least = other[0];
    string_len(first) * 100 + string_len(last) * 10 + if least == "a" { 1 } else { 0 }
}
"#;

/// `vec_sort<string>(names)` was `SPX-T281` without a help, while
/// `names.sort();` sorted the same list: the call is now the same sort.
#[test]
fn vec_sort_takes_a_list_of_texts_on_every_engine() {
    let parsed = program(SORTED_TEXTS);
    assert!(
        verify::verify(&parsed).is_empty(),
        "{:?}",
        verify::verify(&parsed)
    );
    let canonical = format::canonical(&parsed);
    assert!(
        canonical.contains("vec_sort_owned<string>(names)"),
        "{canonical}"
    );
    assert!(
        canonical.contains("vec_sort_owned<string>(more)"),
        "{canonical}"
    );
    let again = parse(&canonical, Path::new("sorted.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    let value = "541";
    assert_eq!(
        run(SORTED_TEXTS, "sorted-texts", false),
        (true, value.to_owned())
    );
    if command_available("clang") {
        assert_eq!(
            run(SORTED_TEXTS, "sorted-texts", true),
            (true, value.to_owned())
        );
    }
    if command_available("node") {
        let web = crate::probes::verify_web(&program(SORTED_TEXTS), &[value]);
        assert!(
            web.status.success(),
            "{}",
            String::from_utf8_lossy(&web.stderr)
        );
    }
    // A list of numbers keeps its own sort.
    let numbers = program("module test.sorted_numbers;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    let v: Vec<i64> = [3, 1];\n    let w = vec_sort<i64>(v);\n    w[0]\n}\n");
    assert!(format::canonical(&numbers).contains("vec_sort<i64>(v)"));
}
