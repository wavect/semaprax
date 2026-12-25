//! A borrowed argument may be an expression, `usize` follows from the declared
//! types around it, and a scalar parameter may be assigned (#2988). Each is the
//! explicit source that `fmt` prints (`docs/SOURCE-SPELLINGS-V1.md`).

use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SUGAR: &str = r#"module test.inferred;

@id("v.find")
fn find(values: borrow Vec<i64>, target: i64) -> i64
    ensures result >= -1
{
    for i in 0..values.len() { if values[i] == target { return i; } }
    -1
}

@id("v.bump")
fn bump(n: i64, step: usize) -> i64
    ensures result > n
{
    n += 1;
    step += 1;
    n + step
}

@id("v.make")
fn make(seed: i64) -> Vec<i64>
{
    [seed, seed + 1, seed + 2]
}

@id("v.name")
fn name() -> string
{
    "four"
}

@id("v.width")
fn width(text: borrow str) -> i64
{
    str_len_bytes(text)
}

@id("v.at")
fn at(values: borrow Vec<i64>, index: usize) -> i64
{
    values[index]
}

@id("v.two")
fn two(first: borrow Vec<i64>, second: borrow Vec<i64>) -> i64
{
    first[0] * 10 + second[0]
}

@id("app.main")
fn main() -> i64
{
    let values = [3, 1, 4];
    let mut j = 0usize;
    j += 1;
    let mut total = find([3, 1, 4, 1, 5], 4) + bump(1, 2) * 10;
    total += at([10, 20, 30], 2) * 100;
    total += two(make(1), make(2)) * 10000;
    total += if j < 2 { width(name()) } else { 0 };
    let mut k = 0;
    while k < find(make(k), 100) + values.len() {
        k += 1;
    }
    total += k * 1000000;
    total += width(string_as_str(name())) * 10000000;
    total
}
"#;

/// Every borrowed owner is computed between two arguments that print.
const ORDER: &str = r#"module test.order;
permit { process.stdout.write }

@id("h.noisy")
fn noisy(value: i64) -> i64
    uses { process.stdout.write }
{
    println(string_from_i64(value));
    value
}

@id("h.make")
fn make(value: i64) -> Vec<i64>
    uses { process.stdout.write }
{
    println(string_from_i64(value));
    [value]
}

@id("h.name")
fn name() -> string
    uses { process.stdout.write }
{
    println("name");
    "four"
}

@id("h.mix")
fn mix(a: i64, b: borrow Vec<i64>, c: i64, d: borrow Vec<i64>) -> i64
{
    a * 1000 + b[0] * 100 + c * 10 + d[0]
}

@id("h.slot")
fn slot(value: usize) -> usize
    uses { process.stdout.write }
{
    println(string_from_i64(i64_from_usize(value)));
    value
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut v = [5, 6];
    v[slot(0)] = v[slot(1)];
    let total = mix(noisy(1), make(2), noisy(3), make(4));
    stdout_write(str_as_bytes(string_as_str(name())));
    println(string_from_i64(total));
    0
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("inferred.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

/// The canonical text of `source`, which has the same graph.
fn explicit(source: &str) -> String {
    let sugar = program(source);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    canonical
}

#[test]
fn inferred_spellings_print_their_explicit_form() {
    let canonical = explicit(SUGAR);
    for part in [
        "for i in 0usize..vec_len<i64>(values)",
        "return i64_from_usize(i);",
        "find(_if",
        "_if22 = _if22 + 1;",
        "j = j + 1usize;",
        "bump(1, 2usize)",
        "i64_from_usize(vec_len<i64>(values))",
        "width(string_as_str(_if",
    ] {
        assert!(canonical.contains(part), "{part}\n{canonical}");
    }
}

#[test]
fn inferred_spellings_agree_on_every_engine() {
    returns(SUGAR, "42123056");
}

/// The interpreter, native C and Core Wasm agree for both spellings.
fn returns(source: &str, value: &str) {
    let canonical = explicit(source);
    for source in [source, canonical.as_str()] {
        for native in [false, true] {
            if native && !crate::backend_tools::command_available("clang") {
                continue;
            }
            let output = crate::probes::run_cli(source, "inferred", native);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let printed = String::from_utf8_lossy(&output.stdout);
            assert_eq!(printed.trim(), value, "native={native}");
        }
        if crate::backend_tools::command_available("node") {
            assert_eq!(web(source), value);
        }
    }
}

/// `main` of the web package that the CLI builds.
fn web(source: &str) -> String {
    const LOADER: &str = r#"import { readFileSync } from "node:fs";
const module = await import("./semaprax.js");
const bytes = new Uint8Array(readFileSync(new URL("./app.wasm", import.meta.url)));
try {
  const value = module.instantiateBytes
    ? (await module.instantiateBytes(bytes)).instance.exports.semaprax_main()
    : (await module.instantiate(bytes)).call("app.main").value;
  console.log(String(value));
} catch (error) {
  console.log(`${error.domainId}/${error.code}`);
}
"#;
    let dir = crate::temp_dir::TempDir::new("inferred-web");
    let file = dir.join("main.spx");
    std::fs::write(&file, source).unwrap();
    let package = dir.join("web");
    let built = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("build")
        .arg(&file)
        .args(["--target", "web", "--output"])
        .arg(&package)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    std::fs::write(package.join("load.mjs"), LOADER).unwrap();
    let run = std::process::Command::new("node")
        .arg(package.join("load.mjs"))
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    dir.close().unwrap();
    String::from_utf8_lossy(&run.stdout).trim().to_owned()
}

/// Elements move within one vector, a computed vector has a length and a named
/// `string` is lent without being given away.
const MOVES: &str = r#"module test.moves;

@id("m.make")
fn make(seed: i64) -> Vec<i64>
{
    [seed, seed + 1]
}

@id("m.width")
fn width(text: borrow str) -> i64
{
    str_len_bytes(text)
}

@id("m.sort")
fn sort(values: own Vec<i64>) -> Vec<i64>
{
    let mut sorted = values;
    for i in 1..sorted.len() {
        let value = sorted[i];
        let mut at = i;
        while at > 0 && value < sorted[at - 1] {
            sorted[at] = sorted[at - 1];
            at = at - 1;
        }
        sorted[at] = value;
    }
    sorted
}

@id("app.main")
fn main() -> i64
{
    let mut v = sort([3, 1, 2]);
    v[v.len() - 1] = v[0] + 7;
    v = vec_set<i64>(v, 0, vec_get<i64>(v, 1));
    let name = "abcd";
    let first = width(name);
    let mut total = v[0] * 100 + v[1] * 10 + v[2];
    let length: i64 = make(1).len();
    total += length * 1000;
    total += if make(1).is_empty() { 0 } else { 10000 };
    total += (first + width(name)) * 100000;
    total
}
"#;

#[test]
fn elements_move_within_a_vector_and_computed_values_are_borrowed() {
    let canonical = explicit(MOVES);
    for part in [
        "vec_set<i64>(sorted, at, _if",
        "string_as_str(name)",
        "vec_len<i64>(_if",
    ] {
        assert!(canonical.contains(part), "{part}\n{canonical}");
    }
    returns(MOVES, "812228");
}

/// An index out of range on either side fails like the written calls, on every
/// engine; a failing element comes before the failing write.
#[test]
fn an_element_move_out_of_range_fails_alike_on_every_engine() {
    let index = ("vector index out of bounds", "semaprax.vec.v1/2");
    let division = ("division by zero", "semaprax.arithmetic.v1/4");
    for (write, (reason, status)) in [
        ("v[0] = v[3];", index),
        ("v[3] = v[0];", index),
        ("v[3] = v[0] / zero;", division),
    ] {
        let source = module(
            "",
            &format!("let zero = 0; let mut v = [1, 2, 3]; {write} 0"),
        );
        let canonical = explicit(&source);
        for source in [&source, &canonical] {
            for native in [false, true] {
                if native && !crate::backend_tools::command_available("clang") {
                    continue;
                }
                let output = crate::probes::run_cli(source, "moves", native);
                let error = String::from_utf8_lossy(&output.stderr);
                assert!(
                    !output.status.success() && error.contains(reason),
                    "{write} native={native}: {error}"
                );
            }
            if crate::backend_tools::command_available("node") {
                assert_eq!(web(source), status, "{write}");
            }
        }
    }
}

#[test]
fn inferred_owners_keep_left_to_right_evaluation() {
    let canonical = explicit(ORDER);
    for source in [ORDER, canonical.as_str()] {
        for native in [false, true] {
            if native && !crate::backend_tools::command_available("clang") {
                continue;
            }
            let output = crate::probes::run_cli(source, "order", native);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let printed = String::from_utf8_lossy(&output.stdout);
            assert_eq!(
                printed.trim(),
                "0\n1\n1\n2\n3\n4\nname\nfour1234",
                "native={native}"
            );
        }
    }
}

fn module(items: &str, body: &str) -> String {
    format!("module test.i;\n{items}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {body}\n}}\n")
}

#[test]
fn inferred_spellings_change_no_check() {
    let owned = "@id(\"a.f\") fn f(n: borrow Vec<i64>) -> i64 { n[0] }";
    let assigned = "@id(\"a.f\") fn f(n: borrow Vec<i64>) -> i64 { n = [1]; 0 }";
    for (items, body, code) in [
        // `usize` arithmetic is not turned into `i64` arithmetic.
        (
            "",
            "let v = [1, 2]; let x: i64 = v.len() - 1; x",
            "SPX-T232",
        ),
        ("", "let j: usize = -1; 0", "SPX-T232"),
        // Only a computed value is given an owner.
        (owned, "f(if true { [1] } else { [2] })", "SPX-O118"),
        // A lent name is still not given away in the same call.
        (
            "@id(\"a.f\") fn f(s: borrow str, t: string) -> i64 { 0 }",
            "let s = \"a\"; f(s, s)",
            "SPX-T265",
        ),
        // A borrowed parameter is not copied.
        (assigned, "let v = [1]; f(v)", "SPX-U101"),
    ] {
        let errors = semaprax::check(&module(items, body), "refused.spx").unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == code),
            "{body}: {errors:?}"
        );
    }
}

#[test]
fn inferred_types_follow_each_scope_and_the_owner_outlives_the_call() {
    // The same name is a `usize` in one branch and an `i64` in the other, and
    // contracts keep reading the argument of an assigned parameter.
    let items = "@id(\"a.f\") fn f(n: i64, flag: bool) -> i64 ensures result > n { if flag { let i = 0usize; if i < 1 { n += 1; } 0 } else { let i = 5; n += i + 1; 0 } n }\n@id(\"a.s\") fn text() -> string { \"four\" }\n@id(\"a.l\") fn length(s: borrow str) -> i64 { str_len_bytes(s) }\n@id(\"a.r\") record R { @id(\"a.r.items\") items: Vec<i64>, }\n@id(\"a.m\") fn make() -> R { R { items: [1] } }\n@id(\"a.u\") fn use_record(r: borrow R) -> i64 { 1 }";
    let body = "let s = \"ab\"; f(1, true) + f(1, false) * 10 + length(string_as_str(s)) * 100 + length(\"abc\") * 1000 + length(text()) * 10000 + length(string_as_str(text())) * 100000 + use_record(make()) * 1000000 + str_len_bytes(string_as_str(string_trim(s))) * 0";
    let source = module(items, body);
    returns(&source, "1443272");
}

/// A body that assigns an `own` collection or a `string` parameter means the
/// function with a `let mut` of a second name.
#[test]
fn an_owned_parameter_is_assigned_like_its_mutable_copy() {
    let functions = |parameters: [&str; 4]| {
        let [s, c, v, q] = parameters;
        let copy = |parameter: &str, name: &str| {
            if parameter == name {
                String::new()
            } else {
                format!("let mut {name} = {parameter}; ")
            }
        };
        format!(
            "@id(\"a.p\") record P {{ @id(\"a.p.x\") x: i64, @id(\"a.p.t\") t: string, }}\n\
             @id(\"a.f\") fn f({s}: string) -> string {{ {}s = s + \"x\"; s }}\n\
             @id(\"a.m\") fn m({c}: own Map<string, i64>, k: string) -> Map<string, i64> {{ {}c[k] = 3; c }}\n\
             @id(\"a.g\") fn g({v}: own Vec<i64>) -> Vec<i64> {{ {}for i in 0..3 {{ v.push(i); }} v.sort(); v[0] = 9; v }}\n\
             @id(\"a.q\") fn grown({q}: own Vec<P>, n: i64) -> Vec<P> {{ {}if n > 0 {{ q.push(P {{ x: n, t: \"a\" }}); }} q }}",
            copy(s, "s"),
            copy(c, "c"),
            copy(v, "v"),
            copy(q, "q"),
        )
    };
    let body = "let l: Vec<i64> = [5]; let w = g(l); let e: Map<string, i64> = map_new(4usize); let d = m(e, \"k\"); let r: Vec<P> = []; w[0] + i64_from_usize(vec_len(w)) * 10 + d[\"k\"] * 100 + i64_from_usize(vec_len(grown(r, 2))) * 1000 + string_len(f(\"a\")) * 10000";
    let short = module(&functions(["s", "c", "v", "q"]), body);
    returns(&short, "21349");
    returns(&module(&functions(["a", "b", "d", "e"]), body), "21349");
    let program = semaprax::parse(&short, Path::new("owned.spx")).unwrap();
    let canonical = semaprax::format::canonical(&program);
    assert!(!canonical.contains("v = vec_push<i64>(v,"), "{canonical}");
    let again = semaprax::parse(&canonical, Path::new("owned.spx")).unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
}

#[test]
fn a_selected_rust_import_without_an_index_says_what_is_missing() {
    for example in [
        "examples/law-packs/foreign-boundary",
        "examples/ri13-m1-regex-url/project",
    ] {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(example)
            .join("semaprax.toml");
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("check")
            .arg(manifest)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{example}");
        let report = String::from_utf8_lossy(&output.stderr);
        assert!(report.contains("SPX-B107"), "{report}");
        assert!(
            report.contains("authenticated Rust API index") && report.contains("is missing"),
            "{report}"
        );
        assert!(report.contains("ri13-m1-regex-url/prepare"), "{report}");
    }
}

/// The value an arm binds and a `let` from a `match` or an `if` have a type
/// (#3036), so counts, conversions and views follow it.
const CHOICES: &str = r#"module test.choices;

@id("c.shape")
variant Shape
{
    @id("c.shape.square")
    Square { @id("c.shape.square.side") side: usize },
    @id("c.shape.empty")
    Empty,
}

@id("c.find")
fn find(from: usize) -> Option<usize>
{
    if from > 1 { Some(from) } else { None }
}

@id("c.name")
fn name(long: bool) -> Option<string>
{
    if long { Some("abcd") } else { None }
}

@id("c.width")
fn width(text: borrow str) -> i64
{
    str_len_bytes(text)
}

@id("c.big")
fn big(shape: Shape) -> i64
{
    match shape {
        Shape::Square { side } => if side > 3 { 1 } else { 2 },
        Shape::Empty {} => 3,
    }
}

@id("c.pick")
fn pick(wanted: string) -> i64
{
    let field = match string_to_i64(wanted) {
        Some(n) => n,
        None => { return 9; },
    };
    let parts = [4, 5, 6];
    if field <= parts.len() { parts[field - 1] } else { 0 }
}

@id("app.main")
fn main() -> i64
{
    let at = match find(3) { Some(found) => found, None => 0usize, };
    let step = if at > 2 { at } else { 1usize };
    let next = step + 1;
    let known = match name(true) { Some(text) => width(text), None => 0, };
    let text = match name(false) { Some(kept) => kept, None => "ab", };
    let index = match string_to_i64("2") { Some(n) => n, None => 1, };
    let row = [7, 8, 9];
    let mut total = if index < row.len() { row[index] } else { 0 };
    total += width(text) * 10 + known * 100;
    total += pick("3") * 1000 + pick("4") * 10000 + pick("x") * 100000;
    total += big(Shape::Square { side: 4usize }) * 1000000;
    if next == 4 { total } else { 0 }
}
"#;

#[test]
fn choices_have_the_type_of_their_branches() {
    let canonical = explicit(CHOICES);
    for part in [
        "side > 3usize",
        "field <= i64_from_usize(vec_len<i64>(parts))",
        "usize_from_i64(field - 1)",
        "at > 2usize",
        "step + 1usize",
        "width(string_as_str(text))",
        "vec_get<i64>(row, usize_from_i64(index))",
    ] {
        assert!(canonical.contains(part), "{part}\n{canonical}");
    }
    returns(CHOICES, "1906429");
}

#[test]
fn a_choice_without_one_type_stays_as_written() {
    for (body, code) in [
        // The branches disagree, and an unknown branch gives no type.
        (
            "let k = match string_to_i64(\"1\") { Some(n) => n, None => 0usize, }; 0",
            "SPX-T216",
        ),
        // Only a `usize` counts a literal.
        (
            "let k = if true { 1u8 } else { 2u8 }; if k < 3 { 1 } else { 0 }",
            "SPX-T208",
        ),
    ] {
        let source = module("", body);
        let errors = verify::verify(&program(&source));
        assert!(
            errors.iter().any(|error| error.code == code),
            "{body}: {errors:?}"
        );
    }
}

/// A literal is a `usize` in every parameter of a compiler function that takes
/// one (#3036).
#[test]
fn compiler_functions_count_their_literals() {
    let items = "@id(\"s.b\") fn bytes(view: borrow Slice<u8>) -> i64 { let part = byte_range(view, 1, 2); let first = match byte_get(part, 0) { Some(b) => i64_from_u8(b), None => 0, }; first }";
    let body = "let text = \"abc\"; let view = string_as_str(text); let mut v: Vec<i64> = [7]; v = vec_reserve_exact<i64>(v, 8); let at = match str_byte_at(view, 2) { Some(b) => i64_from_u8(b), None => 0, }; let zero = bytes_zeroed(3); bytes(str_as_bytes(view)) * 1000 + at * 10 + v[0] - i64_from_usize(byte_len(bytes_as_slice(zero)))";
    let source = module(items, body);
    let canonical = explicit(&source);
    for part in [
        "byte_range(view, 1usize, 2usize)",
        "byte_get(part, 0usize)",
        "vec_reserve_exact<i64>(v, 8usize)",
        "str_byte_at(view, 2usize)",
        "bytes_zeroed(3usize)",
    ] {
        assert!(canonical.contains(part), "{part}\n{canonical}");
    }
    returns(&source, "98994");

    let argument = |call: &str| {
        format!(
            "module test.a;\npermit {{ process.args.read }}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let first: string = {call};\n    string_len(first)\n}}\n"
        )
    };
    assert_eq!(
        explicit(&argument("arg_utf8(0)")),
        explicit(&argument("arg_utf8(0usize)"))
    );
}
