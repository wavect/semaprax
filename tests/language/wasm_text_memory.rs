//! Texts that a Web module keeps in its own memory.
//!
//! Results and failures agree with the interpreter, the count of host calls
//! shows which operations stay inside, and limits count the texts of both sides.
use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{parse, verify, wasm};
use std::path::Path;

const SOURCE: &str = r#"module test.text_memory;

@id("text.hash")
fn hash(text: borrow str) -> i64
{
    let view = str_as_bytes(text);
    let mut value = 7;
    for byte in view {
        value = (value * 31 + i64_from_u8(byte)) % 1000003;
        0
    }
    value
}

@id("text.numbers")
fn numbers() -> i64
{
    let mut total = 0;
    let mut value = 1;
    for i in 0..19 {
        total = total + hash(string_as_str(string_from_i64(value))) + hash(string_as_str(string_from_i64(0 - value - i)));
        value = if i < 18 { value * 10 } else { value };
        0
    }
    total = total + hash(string_as_str(string_from_i64(0 - 9223372036854775807 - 1)));
    total + hash(string_as_str(string_from_usize(0usize))) + hash(string_as_str(string_from_usize(18usize)))
}

// Two texts grow from one shared text. Neither may see the other's bytes.
@id("text.forked")
fn forked() -> i64
{
    let mut total = 0;
    let mut left = "seed é ";
    for i in 0..150 {
        let mut right = string_slice(left, 0, string_len(left));
        right = string_concat(right, "right");
        left = string_concat(left, string_from_i64(i));
        total = (total * 7 + hash(string_as_str(right)) + hash(string_as_str(left))) % 1000003;
        0
    }
    total
}

@id("text.lines")
fn lines() -> i64
{
    let mut text = "";
    for i in 0..500 {
        text = string_concat(text, string_from_i64(i * 37 - 900));
        text = string_concat(text, ";");
        0
    }
    let size = string_len(text);
    let mut start = 0;
    let mut total = 0;
    while start < size {
        let end = string_find(text, ";", start);
        let part = string_slice(text, start, end);
        total = total + match string_to_i64(part) { Option::Some { value } => value, Option::None {} => 1000000, };
        start = end + 1;
        0
    }
    total
}

@id("text.kept")
fn kept() -> i64
{
    let mut texts = vec_with_capacity<string>(300usize);
    for i in 0..300 {
        texts = vec_push<string>(texts, string_concat("line ", string_from_i64(i)));
        0
    }
    i64_from_usize(vec_len<string>(texts))
}

@id("text.outside")
fn outside() -> i64
{
    let text = string_concat("abc", string_from_i64(1));
    string_len(string_slice(text, 2, 5))
}

@id("text.inside")
fn inside() -> i64
{
    let text = string_concat("é", string_from_i64(1));
    string_len(string_slice(text, 1, 3))
}

@id("text.long")
fn long() -> i64
{
    let mut text = "0123456789abcdef";
    for i in 0..21 {
        let half = string_slice(text, 0, string_len(text));
        text = string_concat(text, half);
        0
    }
    string_len(text)
}

@id("text.weigh")
fn weigh(data: borrow Slice<u8>) -> i64
{
    let mut total = 0;
    for byte in data {
        total = total + i64_from_u8(byte);
        0
    }
    total
}

// The memory grows between reads of a window and a write to what it holds.
@id("text.grown")
fn grown() -> i64
{
    let mut values = vec_with_capacity<i64>(64usize);
    for i in 0..64 {
        values = vec_push<i64>(values, i);
        0
    }
    let mut text = "0123456789abcdef";
    let mut total = 0;
    for i in 0..15 {
        for at in 0..64 {
            total = total + vec_get<i64>(values, usize_from_i64(at));
            0
        }
        let half = string_slice(text, 0, string_len(text));
        text = string_concat(text, half);
        values = vec_set<i64>(values, 63usize, i * 1000);
        0
    }
    let mut bytes = bytes_zeroed(64usize);
    total = total + weigh(bytes_as_slice(bytes));
    let more = string_slice(text, 0, string_len(text));
    text = string_concat(text, more);
    bytes = bytes_set(bytes, 63usize, 9u8);
    total = total + weigh(bytes_as_slice(bytes));
    total * 10000000 + string_len(text)
}

"#;

/// Function, observation, and the most host text calls one call may make.
const CASES: &[(&str, &str, u32)] = &[
    ("numbers", "ok|17844538", 0),
    ("forked", "ok|143581", 0),
    ("lines", "ok|4165750", 0),
    ("kept", "ok|300", 0),
    ("outside", "semaprax.text.v1|1", 0),
    ("inside", "semaprax.text.v1|2", 0),
    // The last joins pass the room of the module, and the host refuses one.
    ("long", "semaprax.runtime.v1|3", 13),
    ("grown", "ok|1203671048576", 20),
];

fn program(name: &str) -> (String, semaprax::ast::Program) {
    let source = format!("{SOURCE}@id(\"app.main\")\nfn main() -> i64\n{{\n    {name}()\n}}\n");
    let program = parse(&source, Path::new("text-memory.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    (source, program)
}

/// Builds the case and returns what `script` prints beside the package.
fn node(name: &str, script: &str) -> String {
    let (source, program) = program(name);
    let fixture = Fixture::new(&source);
    let root = fixture.root.join("web");
    wasm::build_web(&program, &root).unwrap();
    let bytes = std::fs::read(root.join("app.wasm")).unwrap();
    wasmparser::Validator::new().validate_all(&bytes).unwrap();
    std::fs::write(root.join("probe.mjs"), script).unwrap();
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
    std::fs::remove_dir_all(&root).unwrap();
    fixture.cleanup();
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn text_cases_in_the_interpreter() {
    for (name, expected, _) in CASES {
        let (source, _) = program(name);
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
fn web_modules_keep_texts_in_their_memory() {
    if !command_available("node") {
        return;
    }
    for (name, expected, calls) in CASES {
        let text = node(
            name,
            r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes, semanticStatus } from './semaprax.js';
let calls = 0;
const instantiate = WebAssembly.instantiate;
WebAssembly.instantiate = (source, imports) => {
  const env = {};
  for (const [name, call] of Object.entries(imports.env)) {
    env[name] = /^spx_(bytes|string)_/.test(name)
      ? (...values) => { calls++; return call(...values); } : call;
  }
  return instantiate.call(WebAssembly, source, { env });
};
const { instance } = await instantiateBytes(await readFile('./app.wasm'));
for (let round = 0; round < 3; round++) {
  calls = 0;
  let seen;
  try { seen = `ok|${instance.exports.semaprax_main()}`; }
  catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    seen = `${status.domain_id}|${status.code}`;
  }
  console.log(`${seen} ${calls}`);
}
"#,
        );
        assert_eq!(text.lines().count(), 3, "{name}");
        for line in text.lines() {
            let (seen, count) = line.rsplit_once(' ').unwrap();
            assert_eq!(&seen, expected, "{name}");
            let count = count.parse::<u32>().unwrap();
            assert!(count <= *calls, "{name}: {count} host calls");
        }
    }
}

/// `kept` holds 300 texts and joins one more to another. A limit one lower fails
/// as it does when the host holds every text.
#[test]
fn text_limits_count_the_texts_of_the_module() {
    if !command_available("node") {
        return;
    }
    let text = node(
        "kept",
        r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './semaprax.js';
const bytes = await readFile('./app.wasm');
for (const maxOwnedByteEntries of [302, 301]) {
  const { instance } = await instantiateBytes(bytes, { maxOwnedByteEntries });
  try {
    for (let round = 0; round < 3; round++) instance.exports.semaprax_main();
    console.log('ok');
  } catch (error) { console.log(error.message); }
}
"#,
    );
    assert_eq!(
        text,
        "ok
SEMAPRAX owned Bytes live entry limit exceeded
"
    );
}

/// The memory starts with little room and grows only for texts that need it.
#[test]
fn text_memory_grows_on_demand() {
    if !command_available("node") {
        return;
    }
    let script = r#"import { readFile } from 'node:fs/promises';
import { instantiateBytes } from './semaprax.js';
const { instance } = await instantiateBytes(await readFile('./app.wasm'));
const pages = () => instance.exports.__spx_byte_memory.buffer.byteLength / 65536;
const before = pages();
instance.exports.semaprax_main();
const once = pages();
instance.exports.semaprax_main();
console.log(before, once, pages() === once);
"#;
    assert_eq!(node("numbers", script), "9 9 true\n");
    assert_eq!(node("grown", script), "9 73 true\n");
}
