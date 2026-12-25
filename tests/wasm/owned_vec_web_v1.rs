//! Generated Web packages for programs that own `Vec<string>` or flat
//! owned-leaf rows, for scalar and Copy-record vectors, and for nested ones.
//! Refused shapes stay covered by `legacy_vec_admission_v1`.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::legacy_web::temporary;

const PROGRAM: &str = include_str!("owned_vec_web_v1/program.spx");
const FULL: &str = "module web.full;

@id(\"web.full.row\")
record Row { name: string, }

@id(\"web.full.main\")
fn main() -> i64
{
    let mut parts = vec_with_capacity<string>(1usize);
    parts = vec_push<string>(parts, \"a\");
    parts = vec_push<string>(parts, \"b\");
    0
}
";

/// An outer activation reads its range after an inner one reused the site,
/// and two range parameters swap places on every recursive call.
const REENTRANT: &str = "module web.reentrant;

@id(\"web.reentrant.walk\")
fn walk(value: borrow str, depth: usize) -> usize
{
    let bytes = str_as_bytes(value);
    let part = byte_range(bytes, depth, byte_len(bytes));
    let inner = if depth < 3usize { walk(value, depth + 1usize) } else { 0usize };
    inner * 10usize + byte_len(part)
}

@id(\"web.reentrant.first\")
fn first(value: borrow Slice<u8>) -> i64
{
    match byte_get(value, 0usize) {
        Option::Some { value: byte } => i64_from_u8(byte) - 96,
        Option::None {} => 0,
    }
}

@id(\"web.reentrant.swap\")
fn swap(left: borrow Slice<u8>, right: borrow Slice<u8>, depth: usize) -> i64
{
    let a = byte_range(left, 1usize, byte_len(left));
    let b = byte_range(right, 1usize, byte_len(right));
    let inner = if depth == 0usize { 0 } else { swap(b, a, depth - 1usize) };
    inner * 100 + first(left) * 10 + first(b)
}

@id(\"web.reentrant.main\")
fn main() -> i64
{
    let text = str\"abcdefgh\";
    let bytes = str_as_bytes(text);
    let low = byte_range(bytes, 0usize, 4usize);
    let high = byte_range(bytes, 4usize, 8usize);
    swap(low, high, 2usize) * 10000 + i64_from_usize(walk(text, 0usize))
}
";

/// Every operation of vectors that hold only scalars or Copy records.
const SCALAR: &str = "module web.scalar;

@id(\"web.scalar.row\")
record Row { @id(\"web.scalar.rank\") rank: i64, @id(\"web.scalar.id\") id: i64, }

@id(\"web.scalar.words\")
fn words(n: i64) -> i64
{
    let text = \"é\" + string_from_i64(n);
    string_len(text)
}

@id(\"web.scalar.main\")
fn main() -> i64
{
    let mut values: Vec<i64> = [5, -3, 9];
    values = vec_reserve_exact<i64>(values, 1usize);
    values.push(words(40));
    values = vec_sort<i64>(values);
    let low = values[0];
    values[0] = low * 2;
    let mut total = 0;
    for value in values {
        total = total * 10 + value;
    }
    let mut parts: Vec<f64> = [2.5, -0.5];
    parts = vec_sort<f64>(parts);
    total += (parts[1] * 4.0) as i64;
    parts = vec_clear<f64>(parts);
    total += vec_len<f64>(parts) as i64 + vec_capacity<f64>(parts) as i64;
    let mut rows = vec_of<Row>(Row { rank: 2, id: 7 }, Row { rank: 1, id: 8 }, Row { rank: 2, id: 9 });
    let distinct = vec_unique_by<Row>(rows, \"id\") && !vec_unique_by<Row>(rows, \"rank\");
    rows = vec_sort_by<Row>(rows, \"rank:asc,id:desc\");
    for borrow row in rows {
        total = total * 10 + row.id;
    }
    let mut grid = vec_with_capacity<Vec<i64>>(2usize);
    grid = vec_push<Vec<i64>>(grid, vec_of<i64>(3, 4));
    grid = vec_push<Vec<i64>>(grid, values);
    let width = vec_row_len<Vec<i64>>(grid, 1usize) as i64;
    total = total * 10 + width * vec_cell<Vec<i64>>(grid, 0usize, 1usize) % 10;
    if distinct { total } else { 0 }
}
";
const SCALAR_FULL: &str = "module web.over;

@id(\"web.over.main\")
fn main() -> i64
{
    let mut values = vec_with_capacity<i64>(1usize);
    values = vec_push<i64>(values, 1);
    values = vec_push<i64>(values, 2);
    values[0usize]
}
";
const SCALAR_OUTSIDE: &str = "module web.outside;

@id(\"web.outside.main\")
fn main() -> i64
{
    let values: Vec<i64> = [1, 2];
    values[2usize]
}
";
/// Owned rows with explicit keys, uniqueness and a scalar field update.
const OWNED_KEYS: &str = "module web.keys;

@id(\"web.keys.row\")
record Row { @id(\"web.keys.name\") name: string, @id(\"web.keys.rank\") rank: i64, }

@id(\"web.keys.main\")
fn main() -> i64
{
    let mut rows = vec_with_capacity<Row>(3usize);
    rows = vec_push<Row>(rows, Row { name: \"b\", rank: 1 });
    rows = vec_push<Row>(rows, Row { name: \"a\", rank: 1 });
    rows = vec_push<Row>(rows, Row { name: \"b\", rank: 5 });
    let mut total = if vec_unique_by<Row>(rows, \"name\") { 100 } else { 0 };
    rows = vec_update_field<Row>(rows, 1usize, 3, \"rank\");
    rows = vec_sort_by<Row>(rows, \"name:desc,rank:desc\");
    for borrow row in rows {
        total = total * 10 + row.rank;
    }
    if vec_unique_by<Row>(rows, \"rank\") { total } else { 0 }
}
";

/// Runs `source` with the CLI, then as a Web package; returns both outputs.
fn run_both(source: &str) -> (String, String) {
    let root = temporary();
    let input = root.join("program.spx");
    fs::write(&input, source).unwrap();
    let cli = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .unwrap()
    };
    let run = cli(&["run", "program.spx", "--max-steps", "10000000"]);
    let built = cli(&["build", "program.spx", "--target", "web", "-o", "package"]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    fs::write(
        root.join("package/probe.mjs"),
        "import { readFile } from 'node:fs/promises';
import { instantiateBytes, semanticStatus } from './semaprax.js';
const { instance } = await instantiateBytes(await readFile('./app.wasm'));
let first;
for (let round = 0; round < 3; round++) {
  let shown;
  try { shown = String(instance.exports.semaprax_main()); }
  catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    shown = `${status.domain_id}/${status.code}`;
  }
  first ??= shown;
  if (shown !== first) throw new Error('repeated call changed its outcome');
}
console.log(first);
",
    )
    .unwrap();
    let node = Command::new("node")
        .arg("probe.mjs")
        .current_dir(root.join("package"))
        .output()
        .unwrap();
    assert!(
        node.status.success(),
        "{}",
        String::from_utf8_lossy(&node.stderr)
    );
    fs::remove_dir_all(&root).unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(run.stdout) + &text(run.stderr), text(node.stdout))
}

#[test]
fn owned_leaf_vectors_run_in_a_generated_web_package() {
    let parsed = semaprax::check(PROGRAM, "program.spx").unwrap();
    let canonical = semaprax::format::canonical(&parsed);
    assert_eq!(
        semaprax::graph::revision(&parsed),
        semaprax::graph::revision(&semaprax::check(&canonical, "canonical.spx").unwrap())
    );
    let (interpreted, web) = run_both(PROGRAM);
    assert_eq!(interpreted, "7450535\n");
    assert_eq!(web, interpreted);
}

#[test]
fn a_full_owned_vector_selects_the_interpreter_status_in_the_web_package() {
    let (interpreted, web) = run_both(FULL);
    assert!(interpreted.contains("semaprax.vec.v1/1 "), "{interpreted}");
    assert_eq!(web, "semaprax.vec.v1/1\n");
}

#[test]
fn scalar_and_copy_record_vectors_run_in_a_generated_web_package() {
    // Sorted, with the first item doubled: -6, 4, 5, 9.
    let (interpreted, web) = run_both(SCALAR);
    assert_eq!(interpreted, "-55281024\n");
    assert_eq!(web, interpreted);
    let (interpreted, web) = run_both(OWNED_KEYS);
    assert_eq!(interpreted, "513\n");
    assert_eq!(web, interpreted);
    for (name, source) in [
        (
            "iterator-operations.spx",
            include_str!("../../examples/iterator-operations.spx"),
        ),
        (
            "lazy-iterator-adapters.spx",
            include_str!("../../examples/lazy-iterator-adapters.spx"),
        ),
    ] {
        let (interpreted, web) = run_both(source);
        assert_eq!(web, interpreted, "{name}");
    }
}

#[test]
fn scalar_vector_failures_keep_the_interpreter_status_in_the_web_package() {
    for (source, code) in [(SCALAR_FULL, 1), (SCALAR_OUTSIDE, 2)] {
        let (interpreted, web) = run_both(source);
        assert!(
            interpreted.contains(&format!("semaprax.vec.v1/{code} ")),
            "{interpreted}"
        );
        assert_eq!(web, format!("semaprax.vec.v1/{code}\n"));
    }
}

#[test]
fn a_reentered_byte_range_keeps_the_view_of_the_outer_activation() {
    let (interpreted, web) = run_both(REENTRANT);
    assert_eq!(interpreted.trim(), "3863165678");
    assert_eq!(web.trim(), "3863165678");
}

#[test]
fn std_text_ops_source_runs_in_a_generated_web_package() {
    // 2,049 fields exceed the 16 live strings a package without a Vec admits.
    let library = include_str!("../../std/text-ops/src/ops.spx");
    let source = format!(
        "{library}
@id(\"web.ops.main\")
fn main() -> i64
{{
    let unit = str\"Ab,\";
    let comma = str\",\";
    let dash = str\"--\";
    let text = repeat(unit, 2048);
    let parts = split(string_as_str(text), comma);
    let joined = join(parts, dash);
    let loud = to_ascii_upper(string_as_str(joined));
    let upper = str\"AB\";
    count(string_as_str(loud), upper) * 100000 + string_len(loud)
}}
"
    );
    let (interpreted, web) = run_both(&source);
    assert_eq!(interpreted, "204808192\n");
    assert_eq!(web, interpreted);
}

/// A `Box` of one scalar through a branch, a borrow, a parameter and a drop.
const BOXED: &str = "module web.boxed;

@id(\"web.boxed.open\")
fn open(value: own Box<i64>) -> i64
{
    box_into_inner<i64>(value)
}

@id(\"web.boxed.pick\")
fn pick(n: i64) -> Box<i64>
{
    if n > 2 {
        box_new<i64>(n * 3)
    } else {
        box_new<i64>(n)
    }
}

@id(\"web.boxed.main\")
fn main() -> i64
{
    let held = pick(5);
    let seen = box_get<i64>(held);
    let flag = box_new<bool>(seen == 15);
    let unused = box_new<i64>(9);
    if box_into_inner<bool>(flag) {
        open(held) * 100 + open(pick(1)) + seen
    } else {
        open(held)
    }
}
";

#[test]
fn a_box_of_one_scalar_runs_in_a_generated_web_package() {
    let (interpreted, web) = run_both(BOXED);
    assert_eq!(interpreted, "1516\n");
    assert_eq!(web, interpreted);
}

#[test]
fn packages_without_an_owned_vector_keep_their_runtime_text() {
    let root = temporary();
    let program = semaprax::check(
        include_str!("../../examples/calculator.spx"),
        "calculator.spx",
    )
    .unwrap();
    semaprax::wasm::build_web(&program, &root.join("package")).unwrap();
    let runtime = fs::read_to_string(root.join("package/semaprax.js")).unwrap();
    assert!(!runtime.contains("createOwnedVecImports"));
    assert!(!runtime.contains("spx_box_new"));
    fs::remove_dir_all(Path::new(&root)).unwrap();
}

/// No expression of this program has a value with `Bytes`, but the parameters
/// own some, so both backends need their release.
#[test]
fn an_unread_parameter_that_owns_bytes_builds_on_both_backends() {
    let source = "module web.unread;

@id(\"web.unread.row\")
record Row {
    @id(\"web.unread.row.name\")
    name: Bytes,
}

@id(\"web.unread.outer\")
record Outer {
    @id(\"web.unread.outer.row\")
    row: Row,
}

@id(\"web.unread.one\")
fn one(value: own Outer) -> i64
{
    1
}

@id(\"web.unread.two\")
fn two(value: own Option<Bytes>) -> i64
{
    2
}

@id(\"web.unread.three\")
fn three(value: borrow Row) -> i64
{
    3
}

@id(\"web.unread.main\")
fn main() -> i64
{
    7
}
";
    assert_eq!(run_both(source), ("7\n".to_owned(), "7\n".to_owned()));
    build_native(source);
}

fn build_native(source: &str) {
    let root = temporary();
    fs::write(root.join("program.spx"), source).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args([
            "build",
            "program.spx",
            "--target",
            "native",
            "-o",
            "program",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    fs::remove_dir_all(&root).unwrap();
}

/// `Inner` is only the payload of a variant, which only signatures and a
/// record field name.
#[test]
fn an_unbuilt_payload_record_is_declared_on_both_backends() {
    let source = "module web.payload;

@id(\"web.payload.inner\")
record Inner {
    @id(\"web.payload.inner.x\")
    x: i64,
}

@id(\"web.payload.proposal\")
variant Proposal {
    @id(\"web.payload.proposal.wrapped\")
    Wrapped {
        @id(\"web.payload.proposal.wrapped.value\")
        value: Inner,
    },
    @id(\"web.payload.proposal.plain\")
    Plain {
        @id(\"web.payload.proposal.plain.value\")
        value: i64,
    },
}

@id(\"web.payload.outer\")
record Outer {
    @id(\"web.payload.outer.proposal\")
    proposal: Proposal,
}

@id(\"web.payload.same\")
fn same(proposal: Proposal) -> Proposal
{
    proposal
}

@id(\"web.payload.hold\")
fn hold(outer: Outer) -> i64
{
    1
}

@id(\"web.payload.main\")
fn main() -> i64
{
    7
}
";
    assert_eq!(run_both(source), ("7\n".to_owned(), "7\n".to_owned()));
    build_native(source);
}

/// The same for text that is only the payload of a variant or outcome.
#[test]
fn an_unread_outcome_that_owns_text_builds_on_both_backends() {
    let declared = "@id(\"web.text.note\")
variant Note {
    @id(\"web.text.note.text\")
    Text {
        @id(\"web.text.note.text.value\")
        value: string,
    },
    @id(\"web.text.note.none\")
    None,
}

";
    for (declaration, ty) in [
        (declared, "Note"),
        ("", "Option<string>"),
        ("", "Result<bool, string>"),
    ] {
        let source = format!(
            "module web.text;

{declaration}@id(\"web.text.drop\")
fn drop_it(value: own {ty}) -> i64
{{
    1
}}

@id(\"web.text.main\")
fn main() -> i64
{{
    7
}}
"
        );
        assert_eq!(
            run_both(&source),
            ("7\n".to_owned(), "7\n".to_owned()),
            "{ty}"
        );
        build_native(&source);
    }
}

/// Only the body of a generic function has text.
#[test]
fn text_inside_a_generic_body_runs_in_a_web_package() {
    for body in [
        "let text = \"abc\";\n    string_len(text)",
        "let text = string_from_char('a');\n    2 + string_len_chars(text)",
    ] {
        let source = format!(
            "module web.generic_text;

@id(\"web.generic.measure\")
fn measure<T>(value: T) -> i64
{{
    {body}
}}

@id(\"web.generic.main\")
fn main() -> i64
{{
    measure<i64>(42)
}}
"
        );
        assert_eq!(run_both(&source), ("3\n".to_owned(), "3\n".to_owned()));
    }
}
