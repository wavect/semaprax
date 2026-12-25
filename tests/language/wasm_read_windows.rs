//! Bytes and elements of vectors that a Web module reads from its own memory.
//! Bytes of the host come from a window that it fills. Those that the program
//! makes, and elements, are in the module itself.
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

/// A module without text or bytes, and a captured closure, which puts adapters
/// before the functions that read vectors.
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

@id("read.sorted")
fn sorted() -> i64
{
    let mut values = vec_with_capacity<i64>(300usize);
    let mut seed = 7;
    for i in 0..300 {
        seed = (seed * 1103 + 12345) % 1000003;
        values = vec_push<i64>(values, seed);
        0
    }
    for i in 1usize..300usize {
        let item = vec_get<i64>(values, i);
        let mut at = i;
        while at > 0usize && vec_get<i64>(values, at - 1usize) > item {
            let moved = vec_get<i64>(values, at - 1usize);
            values = vec_set<i64>(values, at, moved);
            at = at - 1usize;
            0
        }
        values = vec_set<i64>(values, at, item);
        0
    }
    let mut check = 0;
    for i in 0usize..300usize {
        check = (check * 31 + vec_get<i64>(values, i)) % 1000003;
        0
    }
    check
}

"#;

/// Bytes without text, reads in no order across two windows, and copies of which
/// one changes.
const BYTES: &str = r#"module test.byte_windows;

@id("read.count")
fn count(flags: borrow Slice<u8>) -> i64
{
    let mut total = 0;
    for flag in flags {
        total = total + i64_from_u8(flag);
        0
    }
    total
}

@id("read.flags")
fn flags() -> i64
{
    let mut flags = bytes_zeroed(50000usize);
    for i in 0..50000 {
        flags = bytes_set(flags, usize_from_i64(i), u8_from_i64(i * i % 251));
        0
    }
    let mut total = 0;
    for round in 0..20 {
        flags = bytes_set(flags, usize_from_i64(round * 2499), 7u8);
        total = total + round;
        0
    }
    let view = bytes_as_slice(flags);
    for round in 0..3 {
        total = total + count(view);
        0
    }
    total
}

@id("read.pick")
fn pick(data: borrow Slice<u8>, steps: i64, size: i64) -> i64
{
    let mut at = 1;
    let mut total = 0;
    for i in 0..steps {
        at = (at * 7919 + 13) % size;
        total = total + match byte_get(data, usize_from_i64(at)) { Option::Some { value } => i64_from_u8(value), Option::None {} => 1000000, };
        0
    }
    total
}

@id("read.random")
fn random() -> i64
{
    let mut data = bytes_zeroed(131072usize);
    for i in 0..131072 {
        data = bytes_set(data, usize_from_i64(i), u8_from_i64(i * 7 % 253));
        0
    }
    pick(bytes_as_slice(data), 30000, 131071)
}

@id("read.change")
fn change(own_data: own Bytes, value: u8) -> Bytes
{
    let mut data = own_data;
    for i in 0..3 {
        data = bytes_set(data, usize_from_i64(i * 3), value);
        0
    }
    data
}

@id("read.copies")
fn copies() -> i64
{
    let first = change(bytes_zeroed(9usize), 5u8);
    let second = bytes_copy(bytes_as_slice(first));
    let third = change(bytes_copy(bytes_as_slice(second)), 9u8);
    let fourth = change(second, 7u8);
    count(bytes_as_slice(first)) * 10000 + count(bytes_as_slice(third)) * 100 + count(bytes_as_slice(fourth))
}

// Copies of ranges of an array, of `Bytes` and of another range.
@id("read.ranges")
fn ranges() -> i64
{
    let table = [3u8, 1u8, 4u8, 1u8, 5u8, 9u8, 2u8, 6u8, 5u8, 3u8, 5u8, 8u8];
    let whole = array_as_slice(table);
    let first = bytes_copy(byte_range(whole, 1usize, 11usize));
    let view = bytes_as_slice(first);
    let outer = byte_range(view, 0usize, 9usize);
    let second = change(bytes_copy(byte_range(outer, 0usize, 7usize)), 50u8);
    let third = bytes_copy(byte_range(outer, 1usize, 5usize));
    let none = bytes_copy(byte_range(view, 10usize, 10usize));
    count(view) * 1000000 + count(bytes_as_slice(second)) * 1000 + count(bytes_as_slice(third)) * 10
        + i64_from_usize(byte_len(bytes_as_slice(none)))
}

"#;

/// Source, function, observation, and the most host reads one call may make. In
/// a module that holds the bytes, writes of them count too.
const CASES: &[(&str, &str, &str, u32)] = &[
    (SOURCE, "text", "ok|900901", 60),
    (SOURCE, "vectors", "ok|82088772", 0),
    (SOURCE, "changed", "ok|-3792297196", 0),
    (SOURCE, "outside", "semaprax.vec.v1|2", 0),
    (VECTORS, "sorted", "ok|835311", 0),
    (BYTES, "flags", "ok|17692570", 0),
    (BYTES, "random", "ok|3788838", 0),
    (BYTES, "copies", "ok|152721", 0),
    (BYTES, "ranges", "ok|41166190", 0),
    (VECTORS, "captured", "ok|-5503495", 0),
    (VECTORS, "records", "ok|224250", 0),
];

/// The same in a module whose memory may not grow, so the host holds the bytes.
const HOST_HELD: &[(&str, &str, &str, u32)] = &[
    // A write of one element keeps the window.
    (BYTES, "flags", "ok|17692570", 40),
    // 30,000 reads in no order: they pay for two whole windows first.
    (BYTES, "random", "ok|3788838", 17_000),
    (BYTES, "copies", "ok|152721", 0),
    (BYTES, "ranges", "ok|41166190", 0),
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
    let module = CASES
        .iter()
        .map(|case| (case, "|bytes_set\\w*|bytes_zeroed", ""));
    let host = HOST_HELD
        .iter()
        .map(|case| (case, "", ", { maxMemoryBytes: 1 }"));
    for ((source, name, expected, reads), writes, options) in module.chain(host) {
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
    env[name] = /^spx_(bytes_get|vec_get\w*|vec_len\w*@WRITES@)$/.test(name)
      ? (...values) => { reads++; return call(...values); } : call;
  }
  return instantiate.call(WebAssembly, source, { env });
};
const { instance } = await instantiateBytes(await readFile('./app.wasm')@OPTIONS@);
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
"#
            .replace("@WRITES@", writes)
            .replace("@OPTIONS@", options),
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
