//! Vector and byte elements that a Web module reads from its own memory.
//!
//! Results, failures and values read after a change agree with the interpreter;
//! the count of host reads shows that a sequence is not read one element per
//! call.
use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{parse, verify, wasm};
use std::path::Path;

const SOURCE: &str = r#"module test.read_windows;

@id("read.words")
fn words(text: borrow str) -> i64
{
    let view = str_as_bytes(text);
    let mut count = 0;
    let mut inside = false;
    for byte in view {
        let letter = byte != 32u8;
        if letter && !inside { count = count + 1; }
        inside = letter;
        0
    }
    count
}

@id("read.sum")
fn sum(values: borrow Vec<i64>) -> i64
{
    let mut total = 0;
    for value in values {
        total = total + value;
        0
    }
    total
}

@id("read.numbers")
fn numbers(count: i64) -> Vec<i64>
{
    let mut building = vec_with_capacity<i64>(5000usize);
    for i in 0..count {
        building = vec_push<i64>(building, i * 7 - 9000);
        0
    }
    building
}

@id("read.text")
fn text() -> i64
{
    let mut text = "";
    for i in 0..300 {
        text = string_concat(text, "ab cd  efg ");
        0
    }
    let first = words(string_as_str(text));
    text = string_concat(text, "h");
    first * 1000 + words(string_as_str(text))
}

@id("read.vectors")
fn vectors() -> i64
{
    let left = numbers(4096);
    let right = numbers(5000);
    let mut crossed = 0;
    for i in 0..4096 {
        crossed = crossed + vec_get<i64>(left, usize_from_i64(i)) - vec_get<i64>(right, usize_from_i64(4999 - i));
        0
    }
    sum(left) * 3 + sum(right) + crossed
}

@id("read.changed")
fn changed() -> i64
{
    let mut values = numbers(600);
    let mut total = 0;
    for i in 0..600 {
        let at = usize_from_i64(i);
        total = total + vec_get<i64>(values, at) + vec_get<i64>(values, 0usize);
        values = vec_set<i64>(values, 0usize, i);
        total = total + vec_get<i64>(values, 0usize);
        0
    }
    let mut bytes = bytes_zeroed(700usize);
    for i in 0..700 {
        bytes = bytes_set(bytes, usize_from_i64(i), u8_from_i64(i % 251));
        0
    }
    let first = weigh(bytes_as_slice(bytes));
    bytes = bytes_set(bytes, 0usize, 200u8);
    let second = weigh(bytes_as_slice(bytes));
    bytes = bytes_set(bytes, 699usize, 1u8);
    total * 1000 + (second - first) * 10 + weigh(bytes_as_slice(bytes)) - second
}

@id("read.weigh")
fn weigh(data: borrow Slice<u8>) -> i64
{
    let mut total = 0;
    for byte in data {
        total = total + i64_from_u8(byte);
        0
    }
    total
}

@id("read.outside")
fn outside() -> i64
{
    let values = numbers(100);
    let mut total = 0;
    for i in 0..101 {
        total = total + vec_get<i64>(values, usize_from_i64(i));
        0
    }
    total
}

"#;

/// Without text a module has a larger memory, and a captured closure puts
/// adapters before the functions that read windows.
const VECTORS: &str = r#"module test.vector_windows;

@id("read.sum")
fn sum(values: borrow Vec<i64>) -> i64
{
    let mut total = 0;
    for value in values {
        total = total + value;
        0
    }
    total
}

@id("read.numbers")
fn numbers(count: i64) -> Vec<i64>
{
    let mut building = vec_with_capacity<i64>(5000usize);
    for i in 0..count {
        building = vec_push<i64>(building, i * 7 - 9000);
        0
    }
    building
}

@id("read.apply")
fn apply(call: fn(i64) -> i64, value: i64) -> i64
{
    call(value)
}

@id("read.captured")
fn captured() -> i64
{
    let base = sum(numbers(1000));
    apply(fn(value: i64) -> i64 { value + base }, 5)
}

@id("read.Point")
record Point {
    @id("read.Point.x")
    x: i64,
    @id("read.Point.y")
    y: i64,
}

@id("read.records")
fn records() -> i64
{
    let mut points = vec_with_capacity<Point>(300usize);
    for i in 0..300 {
        points = vec_push<Point>(points, Point { x: i, y: i * 3 });
        0
    }
    let mut total = 0;
    for i in 0..300 {
        let point = vec_get<Point>(points, usize_from_i64(i));
        total = total + point.x * 2 + point.y;
        0
    }
    total
}

"#;

/// Source, function, observation, and the most host reads one call may make.
const CASES: &[(&str, &str, &str, u32)] = &[
    (SOURCE, "text", "ok|900901", 60),
    (SOURCE, "vectors", "ok|82088772", 100),
    // Every change ends the window, so these reads mostly reach the host.
    (SOURCE, "changed", "ok|-3792297196", 4000),
    (SOURCE, "outside", "semaprax.vec.v1|2", 30),
    (VECTORS, "captured", "ok|-5503495", 30),
    // Each push asks for the length of a new vector.
    (VECTORS, "records", "ok|224250", 340),
];

fn program(source: &str, name: &str) -> (String, semaprax::ast::Program) {
    let source = format!("{source}@id(\"app.main\")\nfn main() -> i64\n{{\n    {name}()\n}}\n");
    let program = parse(&source, Path::new("read-windows.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    (source, program)
}

#[test]
fn window_cases_in_the_interpreter() {
    for (source, name, expected, _) in CASES {
        let (source, _) = program(source, name);
        let fixture = Fixture::new(&source);
        let options = InterpreterOptions {
            max_steps: 5_000_000,
            ..InterpreterOptions::default()
        };
        let result = interpreter::interpret(&fixture.source, "app.main", &[], &options).unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        let observed = if result.returned {
            format!("ok|{}", outcome["value"].as_str().unwrap())
        } else {
            format!(
                "{}|{}",
                outcome["status"]["domain_id"].as_str().unwrap(),
                outcome["status"]["code"]
            )
        };
        assert_eq!(&observed, expected, "{name}");
        fixture.cleanup();
    }
}

#[test]
fn web_modules_read_elements_from_windows() {
    if !command_available("node") {
        return;
    }
    for (source, name, expected, reads) in CASES {
        let (source, program) = program(source, name);
        let fixture = Fixture::new(&source);
        let root = fixture.root.join("web");
        wasm::build_web(&program, &root).unwrap();
        let bytes = std::fs::read(root.join("app.wasm")).unwrap();
        wasmparser::Validator::new().validate_all(&bytes).unwrap();
        std::fs::write(
            root.join("probe.mjs"),
            r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes, semanticStatus } from './semaprax.js';
let reads = 0;
const instantiate = WebAssembly.instantiate;
WebAssembly.instantiate = (source, imports) => {
  const env = {};
  for (const [name, call] of Object.entries(imports.env)) {
    env[name] = /^spx_(bytes_get|vec_get\w*|vec_len\w*)$/.test(name)
      ? (...values) => { reads++; return call(...values); } : call;
  }
  return instantiate.call(WebAssembly, source, { env });
};
const { instance } = await instantiateBytes(await readFile('./app.wasm'));
for (let round = 0; round < 3; round++) {
  reads = 0;
  let seen;
  try { seen = `ok|${instance.exports.semaprax_main()}`; }
  catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    seen = `${status.domain_id}|${status.code}`;
  }
  console.log(`${seen} ${reads}`);
}
"#,
        )
        .unwrap();
        let output = std::process::Command::new("node")
            .arg("probe.mjs")
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.lines().count(), 3, "{name}");
        for line in text.lines() {
            let (seen, count) = line.rsplit_once(' ').unwrap();
            assert_eq!(&seen, expected, "{name}");
            let count = count.parse::<u32>().unwrap();
            assert!(count <= *reads, "{name}: {count} host reads");
        }
        std::fs::remove_dir_all(&root).unwrap();
        fixture.cleanup();
    }
}
