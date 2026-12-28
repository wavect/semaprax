use crate::backend_tools::command_available;
use crate::temp_dir::TempDir;
use std::path::Path;
use std::process::Command;

use semaprax::{graph, parse, verify, wasm};
use wasmparser::Validator;

const PROGRAM: &str = r#"
module test.web;
@id("math.add")
fn add(left: i64, right: i64) -> i64
    requires left >= 0
    ensures result == left + right
{
    left + right
}
@id("app.main")
fn main() -> i64
    ensures result == 42 && true
{
    add(19, 23)
}
"#;

#[test]
fn emits_a_valid_browser_webassembly_package() {
    let program = parse(PROGRAM, Path::new("web.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let module = wasm::emit_module(&program).unwrap();
    assert_eq!(&module[..8], b"\0asm\x01\0\0\0");

    let fixture = TempDir::new("web");
    let output = fixture.join("package");
    wasm::build_web(&program, &output).unwrap();
    assert!(output.join("app.wasm").is_file());
    assert!(output.join("semaprax.js").is_file());
    assert!(output.join("index.html").is_file());
    assert!(output.join("package.json").is_file());
    assert!(output.join("semaprax.manifest.json").is_file());
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output.join("semaprax.manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["schema"], "semaprax.web.v3");
    assert_eq!(manifest["owned_abi"]["schema"], "semaprax.wasm-owned.v1");
    assert_eq!(manifest["graph_revision"], graph::revision(&program));

    if command_available("node") {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs");
        let result = Command::new("node")
            .arg(script)
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "node failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");

        let scalar_stress = output.join("verify-scalar-runtime-tags.mjs");
        std::fs::write(
            &scalar_stress,
            r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { join } from "node:path";
const directory = process.argv[2];
const runtime = await import(pathToFileURL(join(directory, "semaprax.js")));
const bytes = await readFile(join(directory, "app.wasm"));
for (let index = 0; index < 2050; index += 1) {
  const result = await runtime.instantiateBytes(bytes);
  assert.equal("owned" in result, false);
  assert.equal(result.instance.exports.semaprax_main(), 42n);
}

console.log("scalar-runtime-tags-ok");
"#,
        )
        .unwrap();
        let stress_result = Command::new("node")
            .arg(&scalar_stress)
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            stress_result.status.success(),
            "node scalar stress failed: {}",
            String::from_utf8_lossy(&stress_result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&stress_result.stdout).trim(),
            "scalar-runtime-tags-ok"
        );
    }
}

#[test]
fn byte_range_failures_keep_their_semantic_domain_in_web_packages() {
    if !command_available("node") {
        return;
    }
    for (ordinal, start, end, code) in [(1, 3, 1, 1), (2, 0, 5, 2)] {
        let source = format!(
            r#"
module test.web_byte_range_{ordinal};
@id("app.main")
fn main() -> i64 {{
    let data = [1u8, 2u8, 3u8, 4u8];
    let view = array_as_slice(data);
    let selected = byte_range(view, {start}usize, {end}usize);
    if byte_len(selected) == 0usize {{ 0 }} else {{ 1 }}
}}
"#
        );
        let program = parse(&source, Path::new("web-byte-range.spx")).unwrap();
        assert!(verify::verify(&program).is_empty());
        verify_status(
            &program,
            ordinal,
            format!(
                r#"import assert from "node:assert/strict";
import {{ readFile }} from "node:fs/promises";
import {{ pathToFileURL }} from "node:url";
import {{ join }} from "node:path";
const directory = process.argv[2];
const runtime = await import(pathToFileURL(join(directory, "semaprax.js")));
const {{ instance }} = await runtime.instantiateBytes(await readFile(join(directory, "app.wasm")));
let observed = null;
try {{ instance.exports.semaprax_main(); }} catch (error) {{ observed = runtime.semanticStatus(error); }}
assert.deepEqual(observed, Object.freeze({{schema:"semaprax.status.v1",domain_id:"semaprax.byte-range.v1",code:{code}}}));
"#
            ),
        );
    }
}

#[test]
fn inline_narrow_arithmetic_failures_keep_their_semantic_status() {
    if !command_available("node") {
        return;
    }
    for (ordinal, body) in [
        (
            1,
            "let value = 2147483647i32; let ignored = value + 1i32; 0",
        ),
        (2, "let value = 255u8; let ignored = value + 1u8; 0"),
        (
            3,
            "let value = 18446744073709551615usize; let ignored = value + 1usize; 0",
        ),
    ] {
        let source = format!(
            "module test.web_narrow_{ordinal};\n@id(\"app.main\")\nfn main() -> i64 {{ {body} }}\n"
        );
        let program = parse(&source, Path::new("web-narrow-status.spx")).unwrap();
        assert!(verify::verify(&program).is_empty());
        verify_status(
            &program,
            ordinal,
            r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { join } from "node:path";
const directory = process.argv[2];
const runtime = await import(pathToFileURL(join(directory, "semaprax.js")));
const { instance } = await runtime.instantiateBytes(await readFile(join(directory, "app.wasm")));
let observed = null;
try {
  instance.exports.semaprax_main();
} catch (error) {
  assert(error instanceof RangeError);
  assert.match(error.message, /SEMAPRAX checked arithmetic failure: addition overflow/);
  observed = runtime.semanticStatus(error);
}
assert.deepEqual(observed, Object.freeze({schema:"semaprax.status.v1",domain_id:"semaprax.arithmetic.v1",code:1}));
assert.throws(
  () => runtime.imports.env.spx_add((1n << 63n) - 1n, 1n),
  error => error instanceof RangeError && error.message.includes("SEMAPRAX checked arithmetic failure: addition overflow")
);
"#,
        );
    }
}

fn verify_status(program: &semaprax::ast::Program, ordinal: usize, contents: impl AsRef<[u8]>) {
    let fixture = TempDir::new("web-status");
    let output = fixture.join("package");
    wasm::build_web(program, &output).unwrap();
    Validator::new()
        .validate_all(&std::fs::read(output.join("app.wasm")).unwrap())
        .unwrap();
    let script = output.join("verify-status.mjs");
    std::fs::write(&script, contents).unwrap();
    let result = Command::new("node")
        .arg(script)
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "ordinal={ordinal} stdout={} stderr={}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

/// Beside byte values these calls once took indexes of absent imports and
/// globals, and the package did not load.
#[test]
fn host_commands_beside_byte_values_are_refused() {
    let program = semaprax::check(
        include_str!("../../examples/net_http_get.spx"),
        "net_http_get.spx",
    )
    .unwrap();
    let error = semaprax::wasm::emit_module(&program).unwrap_err();
    assert_eq!(error.code, "SPX-W114");
    assert!(
        error.message.contains("cannot read arguments"),
        "{}",
        error.message
    );
    assert!(error.help.unwrap().contains("semaprax run"));
}

/// The module has one memory page and must not place literals above it.
#[test]
fn text_in_an_unused_template_leaves_a_loadable_module() {
    let program = semaprax::check(
        "module test.template;

@id(\"test.unused\")
fn unused<T>(value: T) -> i64
{
    let key = str\"x\";
    str_len_bytes(key)
}

@id(\"test.main\")
fn main() -> i64
{
    0
}
",
        "template.spx",
    )
    .unwrap();
    let module = semaprax::wasm::emit_module(&program).unwrap();
    Validator::new().validate_all(&module).unwrap();
    // The data section has id 11 and is the last one when it is present.
    assert!(wasmparser::Parser::new(0)
        .parse_all(&module)
        .all(|part| !matches!(part.unwrap(), wasmparser::Payload::DataSection(_))));
}

/// A function value goes through result memory beside owned values.
#[test]
fn a_returned_function_value_beside_bytes_runs() {
    let program = semaprax::check(
        "module test.function_result;

@id(\"test.add\")
fn add(value: i64) -> i64
{
    value + 1
}

@id(\"test.pick\")
fn pick(flag: bool) -> fn(i64) -> i64
{
    if flag { add } else { add }
}

@id(\"test.size\")
fn size(value: own Bytes) -> i64
{
    if byte_len(bytes_as_slice(value)) == 0usize { 6 } else { 0 }
}

@id(\"test.main\")
fn main() -> i64
{
    let callback = pick(true);
    callback(size(bytes_zeroed(0usize)))
}
",
        "function_result.spx",
    )
    .unwrap();
    let module = semaprax::wasm::emit_module(&program).unwrap();
    Validator::new().validate_all(&module).unwrap();
}

/// Every match arm returns, so nothing commits the tail value of `take`.
#[test]
fn an_owned_match_runs_only_without_an_unreachable_tail() {
    let source = r#"module test.unreachable_tail;
@id("test.leaf") record Leaf {@id("test.leaf.payload") payload:Bytes,}
@id("test.outer") record Outer {@id("test.outer.leaf") leaf:Leaf,}
@id("test.take") fn take(value:own Outer)->i64 {
 match own value {Outer{leaf:Leaf{payload}}=>{return i64_from_usize(byte_len(bytes_as_slice(payload)));},};
 0
}
@id("test.main") fn main()->i64 {take(Outer{leaf:Leaf{payload:bytes_zeroed(5usize)}})}
"#;
    let errors = semaprax::check(source, "unreachable_tail.spx").unwrap_err();
    assert!(errors.iter().any(|d| d.code == "SPX-P209"));
    let reachable = source.replace("},};\n 0", "},}");
    let program = semaprax::check(&reachable, "owned_return.spx").unwrap();
    if !command_available("node") {
        return;
    }
    verify_status(
        &program,
        1,
        r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { join } from "node:path";
const directory = process.argv[2];
const runtime = await import(pathToFileURL(join(directory, "semaprax.js")));
const { instance } = await runtime.instantiateBytes(await readFile(join(directory, "app.wasm")));
assert.equal(instance.exports.semaprax_main(), 5n);
"#,
    );
}

#[test]
fn borrowed_text_functions_without_exports_leave_a_valid_module() {
    for body in ["str_contains(a, b)", "str_len_bytes(a) == 1", "a == b"] {
        let source = format!(
            "module test.text;\n@id(\"test.read\") fn read(a: borrow str, b: borrow str) -> bool {{ {body} }}\n@id(\"test.main\") fn main() -> i64 {{ 0 }}\n"
        );
        let program = semaprax::check(&source, "text.spx").unwrap();
        let module = semaprax::wasm::emit_module(&program).unwrap();
        Validator::new().validate_all(&module).unwrap();
    }
}

#[test]
fn a_stdin_reader_parameter_is_refused_like_other_command_input() {
    let program = semaprax::check(
        "module test.reader;\n@id(\"test.done\") fn done(reader: borrow StdinReader) -> bool { stdin_stream_eof(reader) }\n@id(\"test.main\") fn main() -> i64 { 0 }\n",
        "reader.spx",
    )
    .unwrap();
    let error = semaprax::wasm::emit_module(&program).unwrap_err();
    assert_eq!(error.code, "SPX-W114");
}

#[test]
fn a_call_beside_a_resource_parameter_says_what_to_write() {
    let program = semaprax::check(
        "module test.resource;\n@id(\"test.token\") resource Token { @id(\"test.drop\") drop trivial; }\n@id(\"test.seven\") fn seven() -> i64 { 7 }\n@id(\"test.hold\") fn hold(value: own Token) -> i64 { seven() }\n@id(\"test.main\") fn main() -> i64 { 0 }\n",
        "resource.spx",
    )
    .unwrap();
    let error = semaprax::wasm::emit_module(&program).unwrap_err();
    assert_eq!(error.code, "SPX-B104");
    assert!(error.message.contains("use of a resource"));
    assert!(error.help.unwrap().contains("can make no calls"));
}
