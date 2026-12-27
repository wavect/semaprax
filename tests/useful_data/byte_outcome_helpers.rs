//! A helper that takes and returns an authored `Option<u8>` below the public
//! useful-data export and below the native command.

use semaprax::{codegen, parse, wasm};
use std::path::Path;
use std::process::Command;

const HELPERS: &str = r#"
@id("bytes.shift")
fn shift(count: i64, seen: Option<u8>, other: Option<u8>) -> Option<u8>
{
    match seen {
        Option::Some { value } => if value == 97u8 && count == 5 { Option<u8>::Some { value: 98u8 } } else { Option<u8>::None {} },
        Option::None => other,
    }
}

@id("bytes.is")
fn is(seen: Option<u8>, wanted: u8) -> bool
{
    match seen {
        Option::Some { value } => value == wanted,
        Option::None => false,
    }
}

@id("app.main")
fn main() -> i64 { 0 }
"#;

#[test]
fn a_byte_export_calls_helpers_with_an_authored_option() {
    let source = format!(
        "module test.byte_outcomes;\n\n@id(\"bytes.run\")\nfn run(input: borrow Slice<u8>, needle: borrow Slice<u8>) -> bool\n{{\n    is(shift(5, byte_get(input, 0usize), byte_get(needle, 0usize)), 98u8)\n}}\n{HELPERS}"
    );
    let program = semaprax::hir::resolve(&semaprax::check(&source, "outcomes.spx").unwrap());
    let module =
        wasm::emit_resolved_module_with_byte_exports(&program.unwrap(), &["bytes.run".to_owned()])
            .unwrap();
    if !crate::backend_tools::command_available("node") {
        return;
    }
    let root = crate::temp_dir::TempDir::new("byte-outcomes");
    std::fs::write(root.join("app.wasm"), module).unwrap();
    std::fs::write(
        root.join("probe.mjs"),
        r#"import { readFile } from "node:fs/promises";
let instance;
// The slices arrive untagged: an offset into linear memory and a length.
const spx_bytes_get = (carrier, index) => {
  const root = Number(BigInt.asUintN(32, carrier >> 32n)), length = BigInt.asUintN(32, carrier);
  if (root >= 0x40000000) throw Error("carrier");
  const memory = new Uint8Array((instance.exports.__spx_byte_memory ?? instance.exports.memory).buffer);
  return BigInt.asUintN(64, index) < length ? memory[root + Number(index)] : -1;
};
const env = new Proxy({ spx_bytes_get }, { get: (own, name) => own[name] ?? (() => { throw Error(String(name)); }) });
({ instance } = await WebAssembly.instantiate(await readFile("app.wasm"), { env }));
const e = instance.exports, raw = e["spx_data_" + Buffer.from("bytes.run").toString("hex")];
for (const [input, needle, wanted] of [["abc", "x", 1], ["xbc", "b", 0], ["", "b", 1], ["", "a", 0], ["", "", 0]]) {
  const bytes = Buffer.from(input + needle);
  new Uint8Array(e.memory.buffer).set(bytes, 0);
  const got = raw(0, input.length, input.length, needle.length);
  if (e.__spx_data_status_v1.value !== 0 || got !== wanted) throw Error(`${input} ${needle} ${got}`);
}
console.log("ok");
"#,
    )
    .unwrap();
    let output = Command::new("node")
        .arg("probe.mjs")
        .current_dir(root.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ok\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_native_command_calls_helpers_with_an_authored_option() {
    let source = format!(
        "module test.byte_outcomes;\n\npermit {{ process.stdout.write }}\n\n@id(\"bytes.run\")\nfn run(input: borrow Slice<u8>, needle: borrow Slice<u8>) -> bool\n    uses {{ process.stdout.write }}\n{{\n    let moved = is(shift(5, byte_get(input, 0usize), byte_get(needle, 0usize)), 98u8);\n    let written = stdout_write(input);\n    moved && written == byte_len(input)\n}}\n{HELPERS}"
    );
    let program = parse(&source, Path::new("outcomes.spx")).unwrap();
    let generated = codegen::emit_c_with_native_command(&program, "bytes.run").unwrap();
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let root = crate::temp_dir::TempDir::new("byte-outcomes-native");
    let file = root.join("command.c");
    let binary = root.join("command");
    std::fs::write(&file, generated).unwrap();
    for optimization in ["-O0", "-O2"] {
        let compiled = Command::new("clang")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", optimization])
            .arg(&file)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        for (input, needle, wanted) in [("abc", "x", 0), ("xbc", "b", 1), ("", "b", 0)] {
            let (output, written) =
                crate::piped_command::run(Command::new(&binary).arg(needle), input.as_bytes());
            written.unwrap();
            assert_eq!(output.status.code(), Some(wanted), "{input} {needle}");
            // A command that returns false publishes nothing.
            let published = if wanted == 0 { input } else { "" };
            assert_eq!(output.stdout, published.as_bytes());
        }
    }
}

#[test]
fn public_word_matches_run_real_library_exports_with_fixed_scratch_and_status() {
    let source = format!(
        "{}\n{}",
        include_str!("../../std/bytes/src/bytes.spx").replacen(
            "module std.bytes;",
            "module app;",
            1
        ),
        r#"
@id("words.read")
fn read_word(input: borrow Slice<u8>) -> usize {
    match byte_read_le(input, 0usize, byte_len(input)) {
        Option::None {} => 7usize,
        Option::Some { value } => value,
    }
}
@id("words.find")
fn find_byte(input: borrow Slice<u8>) -> i64 { index_of(input, 255u8) }
@id("app.main")
fn main() -> i64 { 0 }
"#
    );
    let program = semaprax::hir::resolve(&semaprax::check(&source, "words.spx").unwrap()).unwrap();
    let exports = [
        "words.read",
        "words.find",
        "std.bytes.equals",
        "std.bytes.starts_with",
        "std.bytes.ends_with",
    ]
    .map(str::to_owned);
    let module = wasm::emit_resolved_module_with_byte_exports(&program, &exports).unwrap();
    if !crate::backend_tools::command_available("node") {
        return;
    }
    let root = crate::temp_dir::TempDir::new("word-export");
    std::fs::write(root.join("app.wasm"), module).unwrap();
    std::fs::write(
        root.join("probe.mjs"),
        r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
const module = await WebAssembly.compile(await readFile("app.wasm"));
assert.deepEqual(WebAssembly.Module.imports(module).map(i => i.name), [
  "spx_add","spx_sub","spx_mul","spx_div","spx_rem","spx_neg","spx_contract_fail",
  "spx_bytes_copy","spx_bytes_get","spx_bytes_drop","spx_bytes_as_slice"
]);
const view = c => {
  const offset = Number(BigInt.asUintN(32, c >> 32n)), length = Number(BigInt.asUintN(32, c));
  assert(offset + length <= 65536);
  return new Uint8Array(e.memory.buffer, offset, length);
};
const env = new Proxy({
  spx_bytes_as_slice(c) { view(c); return c; },
  spx_bytes_get(c,i) { return view(c)[Number(BigInt.asUintN(64, i))] ?? -1; },
  spx_add:(a,b)=>a+b, spx_sub:(a,b)=>a-b, spx_neg:a=>-a
}, { get: (own,name) => own[name] ?? (()=>{throw Error(String(name));}) });
const e = (await WebAssembly.instantiate(module, {env})).exports;
assert.equal(e.__spx_data_scratch_base_v1.value, 0);
assert.equal(e.__spx_data_scratch_capacity_v1.value, 65536);
const bytes = new Uint8Array(e.memory.buffer);
const check = (id,args,wanted,status=0) => {
  assert.equal(e["spx_data_" + Buffer.from(id).toString("hex")](...args), wanted);
  assert.equal(e.__spx_data_status_v1.value,status);
};
bytes.set([0,255,1,2,3,4,5,128,42],21);
check("words.read",[21,8],BigInt.asIntN(64,0x800504030201ff00n));
check("words.read",[21,2],65280n);
check("words.read",[21,9],7n);
check("words.read",[65536,0],7n);
check("words.read",[65536,1],0n,11);
check("words.find",[21,9],1n);
check("std.bytes.equals",[21,9,21,9],1);
check("std.bytes.equals",[21,9,22,8],0);
check("std.bytes.starts_with",[21,9,21,8],1);
check("std.bytes.ends_with",[21,9,22,8],1);
check("std.bytes.ends_with",[21,9,21,8],0);
check("std.bytes.ends_with",[21,9,65536,0],1);
check("std.bytes.equals",[0,32769,0,32768],0,11);
"#,
    )
    .unwrap();
    let output = Command::new("node")
        .arg("probe.mjs")
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn public_word_matches_refuse_storage_escape_guards_and_other_sources() {
    let read = "byte_read_le(input, 0usize, 1usize)";
    let arms = "Option::Some { value } => value, Option::None {} => 0usize,";
    let denied = [
        ("Option<usize>", read.to_owned()),
        ("usize", format!("let saved = {read}; match saved {{ {arms} }}")),
        ("usize", format!("let wrapped = match {read} {{ Option::Some {{ value }} => byte_get(input, value), Option::None {{}} => byte_get(input, 0usize), }}; match wrapped {{ Option::Some {{ value }} => usize_from_u8(value), Option::None {{}} => 0usize, }}")),
        ("usize", format!("match Option<usize>::Some {{ value: 1usize }} {{ {arms} }}")),
        ("usize", format!("match {read} {{ Option::Some {{ value }} if value == 0usize => 1usize, {arms} }}")),
        ("usize", format!("match {read} {{ Option::Some {{ value }} => value, _ => 0usize, }}")),
        ("usize", format!("match {read} {{ Option::Some {{ value }} => {{ let saved = {read}; value }}, Option::None {{}} => 0usize, }}")),
        ("usize", format!("match byte_read_le(input, {{ let saved = {read}; 0usize }}, 1usize) {{ {arms} }}")),
    ];
    for (result, body) in denied {
        let source = format!(
            "module words; @id(\"words.read\") fn read_word(input: borrow Slice<u8>) -> {result} {{ {body} }} @id(\"app.main\") fn main() -> i64 {{ 0 }}"
        );
        let checked =
            semaprax::check(&source, "denied.spx").unwrap_or_else(|e| panic!("{body}: {e:?}"));
        let program = semaprax::hir::resolve(&checked).unwrap();
        let err =
            wasm::emit_resolved_module_with_byte_exports(&program, &["words.read".to_owned()])
                .unwrap_err();
        assert_eq!(err.code, "SPX-W121", "{body}: {err:?}");
    }
}
