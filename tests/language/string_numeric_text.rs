//! Canonical integer-to-decimal string operations across all three runtime lanes.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{codegen, format, graph, hir, parse, verify, wasm};

const SOURCE: &str = r#"
module test.numeric_text;

@id("numeric_text.check")
fn check() -> i64
{
    let negative = string_from_i64(-42);
    let maximum = string_from_usize(18446744073709551615usize);
    if negative == "-42" && maximum == "18446744073709551615" && string_len(negative) == 3 && string_len(maximum) == 20 { 7 } else { 9 }
}

@id("app.main")
fn main() -> i64
{
    check()
}
"#;

/// Every digit count edge: zero, one and two digits, both signs, both limits.
const LIMITS: &str = r#"
module test.numeric_limits;

@id("numeric_text.check")
fn check() -> i64
{
    let text = string_from_i64(0) + "," + string_from_i64(9) + "," + string_from_i64(10) + "," + string_from_i64(-1) + "," + string_from_i64(-10) + "," + string_from_i64(100200);
    let low = string_from_i64(-9223372036854775808);
    let high = string_from_i64(9223372036854775807);
    let sizes = string_from_usize(0usize) + "," + string_from_usize(1000usize) + "," + string_from_usize(18446744073709551615usize);
    if text == "0,9,10,-1,-10,100200" && low == "-9223372036854775808" && high == "9223372036854775807" && sizes == "0,1000,18446744073709551615" { 7 } else { 9 }
}

@id("app.main")
fn main() -> i64
{
    check()
}
"#;

#[test]
fn numeric_text_calls_round_trip_and_bind_reserved_identities() {
    let program = parse(SOURCE, Path::new("numeric-text.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, Path::new("numeric-text-canonical.spx")).unwrap();
    assert_eq!(format::canonical(&reparsed), canonical);
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains("\"callee\":\"core.string.from_i64\""));
    assert!(graph.contains("\"callee\":\"core.string.from_usize\""));

    let resolved = hir::resolve(&program).unwrap();
    let rendered = format!("{resolved:#?}");
    assert!(rendered.contains("core.string.from_i64"));
    assert!(rendered.contains("core.string.from_usize"));
}

#[test]
fn numeric_text_argument_types_are_exact_and_names_are_reserved() {
    let wrong = parse(
        "module test.wrong; @id(\"app.main\") fn main() -> i64 { let text = string_from_i64(1usize); string_len(text) }",
        Path::new("numeric-text-wrong.spx"),
    )
    .unwrap();
    let diagnostics = verify::verify(&wrong);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "SPX-T205"
            && diagnostic.message.contains("string_from_i64")
            && diagnostic.message.contains("expects i64")
    }));

    let shadow = parse(
        "module test.shadow; @id(\"test.shadow.call\") fn string_from_usize(value: usize) -> string { \"x\" } @id(\"app.main\") fn main() -> i64 { 0 }",
        Path::new("numeric-text-shadow.spx"),
    )
    .unwrap();
    assert!(verify::verify(&shadow)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-S113"));
}

#[test]
fn reference_interpreter_renders_signed_and_portable_size_values() {
    for source in [SOURCE, LIMITS] {
        let interpreted = crate::probes::interpret_canonical(source, "numeric_text.check");
        assert!(
            interpreted.envelope.contains("\"kind\":\"returned\"")
                && interpreted.envelope.contains("\"value\":\"7\""),
            "{}",
            interpreted.envelope
        );
    }
}

#[test]
fn native_numeric_text_helpers_are_gated_and_execute() {
    let program = parse(SOURCE, Path::new("numeric-text-native.spx")).unwrap();
    let generated = codegen::emit_c(&program).unwrap();
    assert!(generated.contains("spx_string_from_i64(int64_t value)"));
    assert!(generated.contains("spx_string_from_usize(uint64_t value)"));

    let plain = parse(
        "module test.plain; @id(\"app.main\") fn main() -> i64 { 7 }",
        Path::new("numeric-text-plain.spx"),
    )
    .unwrap();
    let plain = codegen::emit_c(&plain).unwrap();
    assert!(!plain.contains("spx_string_from_i64(int64_t value)"));
    assert!(!plain.contains("spx_string_from_usize(uint64_t value)"));

    if command_available("clang") {
        let output = crate::probes::run_native(&program);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");
        let limits = parse(LIMITS, Path::new("numeric-limits.spx")).unwrap();
        crate::probes::assert_native_main_exit_at_o0_o2(
            &codegen::emit_c(&limits).unwrap(),
            "numeric-limits",
            7,
        );
    }
}

#[test]
fn core_wasm_numeric_text_operations_execute_in_node() {
    if !command_available("node") {
        return;
    }
    for source in [SOURCE, LIMITS] {
        let program = parse(source, Path::new("numeric-text-wasm.spx")).unwrap();
        let bytes = wasm::emit_module(&program).unwrap();
        wasmparser::Validator::new().validate_all(&bytes).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("spx_string_from_i64"));
        assert!(text.contains("spx_string_from_usize"));

        let output = crate::node_probe::run_node_probe(
            &bytes,
            r#"import { readFile } from "node:fs/promises";
const bytes = await readFile(process.argv[2]);
const strings = new Map(); let next = 1;
const handle = value => { const id = next++; strings.set(id, value); return BigInt(id); };
let instance;
const env = {
  spx_add:(a,b)=>a+b, spx_sub:(a,b)=>a-b, spx_mul:(a,b)=>a*b,
  spx_div:(a,b)=>a/b, spx_rem:(a,b)=>a%b, spx_neg:a=>-a,
  spx_contract_fail:()=>{throw Error("contract")},
  spx_string_new:(ptr,len)=>handle(new TextDecoder().decode(new Uint8Array(instance.exports.memory.buffer,ptr,len))),
  spx_string_eq:(a,b)=>strings.get(Number(a))===strings.get(Number(b))?1:0,
  spx_string_clone:a=>handle(strings.get(Number(a))),
  spx_string_len:a=>BigInt(new TextEncoder().encode(strings.get(Number(a))).length),
  spx_string_concat:(a,b)=>handle(strings.get(Number(a))+strings.get(Number(b))),
  spx_string_from_i64:value=>handle(value.toString()),
  spx_string_from_usize:value=>handle(BigInt.asUintN(64,value).toString()),
};
({instance}=await WebAssembly.instantiate(bytes,{env}));
const result=instance.exports.semaprax_main();
if(result!==7n)throw Error(`unexpected result ${result}`);
console.log(result.toString());
"#,
            &[],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");
    }
}
