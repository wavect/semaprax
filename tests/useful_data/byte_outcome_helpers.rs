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
