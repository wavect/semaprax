//! Generated Web packages for programs that own `Vec<string>` or flat
//! owned-leaf rows. The refused scalar-only family stays covered by
//! `legacy_vec_admission_v1`.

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
    fs::remove_dir_all(Path::new(&root)).unwrap();
}
