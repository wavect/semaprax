//! Scalar Core-Wasm local-index and nested-expression regressions.

use crate::core_probe::{run_assertions, write_new};
use std::fs;
use std::path::Path;

use semaprax::{format, graph, hir, interpreter, parse, verify, wasm};
use wasmparser::Validator;

fn module(source: &str) -> Vec<u8> {
    let program = parse(source, Path::new("scalar-local-layout.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, Path::new("canonical.spx")).unwrap();
    assert_eq!(format::canonical(&reparsed), canonical);
    assert!(graph::to_json(&program).unwrap().contains("\"app.main\""));
    let bytes = wasm::emit_resolved_module(&hir::resolve(&program).unwrap()).unwrap();
    assert_eq!(bytes, wasm::emit_module(&reparsed).unwrap());
    Validator::new().validate_all(&bytes).unwrap();
    bytes
}

fn execute(source: &str) {
    let directory = crate::temp_dir::reserve_in(&std::env::temp_dir(), "scalar-local-layout");
    let source_path = directory.join("case.spx");
    let wasm_path = directory.join("case.wasm");
    write_new(&source_path, source.as_bytes());
    write_new(&wasm_path, &module(source));

    let interpreted = interpreter::interpret(
        &source_path,
        "app.main",
        &[],
        &interpreter::InterpreterOptions::default(),
    )
    .unwrap();
    assert!(interpreted.returned, "{}", interpreted.envelope);
    let envelope: serde_json::Value = serde_json::from_str(&interpreted.envelope).unwrap();
    assert_eq!(
        envelope["payload"]["outcome"],
        serde_json::json!({"kind":"returned", "type":"i64", "value":"7"})
    );

    let script = r#"
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const env = Object.fromEntries([
  'spx_add', 'spx_sub', 'spx_mul', 'spx_div', 'spx_rem', 'spx_neg', 'spx_contract_fail',
].map(name => [name, () => { throw new Error(`unexpected host import ${name}`); }]));
const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[1]), { env });
for (let repeat = 0; repeat < 3; repeat++) assert.equal(instance.exports.semaprax_main(), 7n);
"#;
    run_assertions(script, &wasm_path);

    assert_eq!(fs::read(&source_path).unwrap(), source.as_bytes());
    fs::remove_file(source_path).unwrap();
    fs::remove_file(wasm_path).unwrap();
    fs::remove_dir(directory).unwrap();
}

#[test]
fn parameter_offsets_keep_all_scalar_scratch_disjoint_from_parameters_and_lets() {
    execute(
        r#"
module test.scalar_offsets;

@id("case.i32_binary")
fn i32_binary(left: i32, right: i32) -> i32 {
    let first = left + right;
    let second = left * 2i32;
    first + second
}

@id("case.i32_neg")
fn i32_neg(left: i32, right: i32) -> i32 {
    let first = left + right;
    let second = -left;
    first + second
}

@id("case.u8")
fn u8_value(left: u8, right: u8) -> u8 {
    let first = left + right;
    let second = left + 1u8;
    first + second
}

@id("case.usize")
fn usize_value(left: usize, right: usize) -> usize {
    let first = left + right;
    let second = left + 1usize;
    first + second
}

@id("app.main")
fn main() -> i64 {
    if i32_binary(2i32, 3i32) == 9i32
        && i32_neg(2i32, 3i32) == 3i32
        && u8_value(1u8, 2u8) == 5u8
        && usize_value(1usize, 2usize) == 5usize
    { 7 } else { 9 }
}
"#,
    );
}

#[test]
fn nested_right_i32_arithmetic_preserves_the_outer_left_operand() {
    execute(
        r#"
module test.scalar_nested_i32;

@id("case.seven")
fn seven() -> i32 { 7i32 }
@id("case.eleven")
fn eleven() -> i32 { 11i32 }
@id("case.three")
fn three() -> i32 { 3i32 }
@id("case.five")
fn five() -> i32 { 5i32 }

@id("app.main")
fn main() -> i64 {
    let a = 7i32 + 11i32 * 3i32;
    let b = seven() - eleven() * three();
    let c = seven() * (eleven() + three());
    let d = (seven() + eleven()) * (three() + five());
    let e = seven() + (eleven() * (three() - five()));
    let f = (eleven() * three()) - five();
    if a == 40i32 && b == -26i32 && c == 98i32
        && d == 144i32 && e == -15i32 && f == 28i32
    { 7 } else { 9 }
}
"#,
    );
}

fn check_literal_layout(literals: &[&str]) {
    use wasmparser::{DataKind, Parser, Payload};

    let expression = literals
        .iter()
        .map(|s| format!("string_len(\"{s}\")"))
        .collect::<Vec<_>>()
        .join(" + ");
    let bytes = module(&format!(
        "module test.literals;\n@id(\"app.main\") fn main() -> i64 {{ {expression} }}\n"
    ));

    // The sum visits literals left to right. Repeated values reuse storage,
    // but every occurrence must still materialize its own handle.
    let mut offsets = std::collections::BTreeMap::new();
    let mut table = String::new();
    let mut calls = Vec::new();
    for &text in literals {
        let offset = *offsets.entry(text).or_insert_with(|| {
            let start = 1024 + table.len();
            table.push_str(text);
            start
        });
        calls.push((offset, text.len(), text));
    }
    let mut memory = None;
    let mut data = None;
    for payload in Parser::new(0).parse_all(&bytes) {
        match payload.unwrap() {
            Payload::MemorySection(section) => {
                assert_eq!(section.count(), 1);
                memory = Some(section.into_iter().next().unwrap().unwrap());
            }
            Payload::DataSection(section) => {
                assert_eq!(section.count(), 1);
                data = Some(section.into_iter().next().unwrap().unwrap());
            }
            _ => {}
        }
    }
    let pages = (1024 + table.len()).div_ceil(65_536);
    assert_eq!(memory.unwrap().initial, pages as u64);
    let segment = data.unwrap();
    let DataKind::Active {
        memory_index: 0,
        offset_expr,
    } = segment.kind
    else {
        panic!("expected active literal data in memory 0");
    };
    assert!(matches!(
        offset_expr.get_operators_reader().read().unwrap(),
        wasmparser::Operator::I32Const { value: 1024 }
    ));
    assert_eq!(segment.data, table.as_bytes());

    let directory = crate::temp_dir::reserve_in(&std::env::temp_dir(), "scalar-literals");
    let wasm_path = directory.join("case.wasm");
    let expected_path = directory.join("case.json");
    write_new(&wasm_path, &bytes);
    write_new(
        &expected_path,
        &serde_json::to_vec(&(pages, calls)).unwrap(),
    );
    let script = r#"
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
const file = process.argv[1];
const [pages, calls] = JSON.parse(readFileSync(join(dirname(file), 'case.json'), 'utf8'));
const mod = new WebAssembly.Module(readFileSync(file));
const env = Object.fromEntries(WebAssembly.Module.imports(mod).map(({name}) =>
  [name, () => { throw Error('unexpected import ' + name); }]));
let next = 0;
env.spx_add = (a, b) => a + b;
env.spx_string_new = (ptr, len) => {
  const [offset, length, text] = calls[next];
  assert.deepEqual([ptr, len], [offset, length]);
  assert.deepEqual(Buffer.from(memory.buffer, ptr, len), Buffer.from(text));
  return BigInt(++next);
};
env.spx_string_len = handle => BigInt(calls[Number(handle) - 1][1]);
const { memory, semaprax_main } = new WebAssembly.Instance(mod, { env }).exports;
assert.equal(memory.buffer.byteLength, pages * 65536);
assert.equal(semaprax_main(), calls.reduce((sum, [, len]) => sum + BigInt(len), 0n));
assert.equal(next, calls.length);
"#;
    run_assertions(script, &wasm_path);
    fs::remove_file(expected_path).unwrap();
    fs::remove_file(wasm_path).unwrap();
    fs::remove_dir(directory).unwrap();
}

#[test]
fn raw_string_data_pages_cover_distinct_utf8_bytes_after_the_base() {
    check_literal_layout(&[""]);
    check_literal_layout(&[&"a".repeat(64_512)]);
    check_literal_layout(&[&"a".repeat(64_513)]);
    check_literal_layout(&[&format!("{}é", "a".repeat(64_511))]);
    let repeated = "b".repeat(32_257);
    check_literal_layout(&[&repeated, "", &repeated, "é", ""]);
    check_literal_layout(&[
        &"a".repeat(44_000),
        &"b".repeat(44_000),
        &"c".repeat(44_000),
    ]);
}

#[test]
fn raw_string_offsets_straddle_the_two_byte_signed_leb_boundary() {
    for offset in 8191..=8193 {
        check_literal_layout(&[&"a".repeat(offset - 1024), "z"]);
    }
}
