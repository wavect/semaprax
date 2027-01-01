//! Runtime equivalence for Function Value v1.  The source keeps callback
//! values private while exercising genuine dynamic dispatch in every lane.

use crate::backend_tools::command_available;
use std::path::Path;
use std::process::Command;

use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{codegen, format, parse, verify, wasm};

#[path = "function_values_owned_runtime.rs"]
mod function_values_owned_runtime;

const SOURCE: &str = r#"
module test.function_values_runtime;
@id("fv.inc") fn inc(value: i64) -> i64 { value + 1 }
@id("fv.dec") fn dec(value: i64) -> i64 { value - 1 }
@id("fv.pick") fn pick(flag: bool) -> fn(i64) -> i64 { if flag { inc } else { dec } }
@id("fv.pass") fn pass(callback: fn(i64) -> i64) -> fn(i64) -> i64 { callback }
@id("fv.apply") fn apply(callback: fn(i64) -> i64, value: i64) -> i64 { callback(value) }
@id("fv.nested") fn nested(flag: bool, value: i64) -> i64 { apply(pass(pick(flag)), value) }
@id("fv.i32") fn identity_i32(value: i32) -> i32 { value }
@id("fv.i32.alt") fn alternate_i32(value: i32) -> i32 { value }
@id("fv.i32.pick") fn pick_i32(flag: bool) -> fn(i32) -> i32 { if flag { identity_i32 } else { alternate_i32 } }
@id("fv.i32.probe") fn probe_i32(flag: bool) -> i64 { let callback = pick_i32(flag); if callback(7i32) == 7i32 { 1 } else { 0 } }
@id("fv.u8") fn identity_u8(value: u8) -> u8 { value }
@id("fv.u8.alt") fn alternate_u8(value: u8) -> u8 { value }
@id("fv.u8.pick") fn pick_u8(flag: bool) -> fn(u8) -> u8 { if flag { identity_u8 } else { alternate_u8 } }
@id("fv.u8.probe") fn probe_u8(flag: bool) -> i64 { let callback = pick_u8(flag); if callback(7u8) == 7u8 { 1 } else { 0 } }
@id("fv.usize") fn identity_usize(value: usize) -> usize { value }
@id("fv.usize.alt") fn alternate_usize(value: usize) -> usize { value }
@id("fv.usize.pick") fn pick_usize(flag: bool) -> fn(usize) -> usize { if flag { identity_usize } else { alternate_usize } }
@id("fv.usize.probe") fn probe_usize(flag: bool) -> i64 { let callback = pick_usize(flag); if callback(7usize) == 7usize { 1 } else { 0 } }
@id("fv.char") fn identity_char(value: char) -> char { value }
@id("fv.char.alt") fn alternate_char(value: char) -> char { value }
@id("fv.char.pick") fn pick_char(flag: bool) -> fn(char) -> char { if flag { identity_char } else { alternate_char } }
@id("fv.char.probe") fn probe_char(flag: bool) -> i64 { let callback = pick_char(flag); if callback('x') == 'x' { 1 } else { 0 } }
@id("fv.f32") fn identity_f32(value: f32) -> f32 { value }
@id("fv.f32.alt") fn alternate_f32(value: f32) -> f32 { value }
@id("fv.f32.pick") fn pick_f32(flag: bool) -> fn(f32) -> f32 { if flag { identity_f32 } else { alternate_f32 } }
@id("fv.f32.probe") fn probe_f32(flag: bool) -> i64 { let callback = pick_f32(flag); if callback(7.0f32) == 7.0f32 { 1 } else { 0 } }
@id("fv.f64") fn identity_f64(value: f64) -> f64 { value }
@id("fv.f64.alt") fn alternate_f64(value: f64) -> f64 { value }
@id("fv.f64.pick") fn pick_f64(flag: bool) -> fn(f64) -> f64 { if flag { identity_f64 } else { alternate_f64 } }
@id("fv.f64.probe") fn probe_f64(flag: bool) -> i64 { let callback = pick_f64(flag); if callback(7.0f64) == 7.0f64 { 1 } else { 0 } }
@id("fv.bool") fn identity_bool(value: bool) -> bool { value }
@id("fv.bool.alt") fn alternate_bool(value: bool) -> bool { value }
@id("fv.bool.pick") fn pick_bool(flag: bool) -> fn(bool) -> bool { if flag { identity_bool } else { alternate_bool } }
@id("fv.bool.probe") fn probe_bool(flag: bool) -> i64 { let callback = pick_bool(flag); if callback(true) == true { 1 } else { 0 } }
@id("app.main") fn main() -> i64 { nested(true, nested(false, 42)) + probe_i32(true) + probe_i32(false) + probe_u8(true) + probe_u8(false) + probe_usize(true) + probe_usize(false) + probe_char(true) + probe_char(false) + probe_f32(true) + probe_f32(false) + probe_f64(true) + probe_f64(false) + probe_bool(true) + probe_bool(false) }
"#;

fn required_or_available(command: &str, requirement: &str) -> bool {
    let available = command_available(command);
    assert!(
        available || std::env::var_os(requirement).is_none(),
        "{requirement} requires {command} for Function Value v1 runtime evidence",
    );
    available
}

fn checked() -> semaprax::ast::Program {
    let program = parse(SOURCE, Path::new("function-values-runtime.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    assert_eq!(
        canonical,
        format::canonical(
            &parse(
                &canonical,
                Path::new("function-values-runtime-canonical.spx")
            )
            .unwrap()
        )
    );
    program
}

#[test]
fn callback_runtime_matches_repeated_interpreter_native_o0_o2_and_wasm() {
    let program = checked();
    let fixture = crate::temp_dir::TempDir::new("function-runtime");
    let path = fixture.join("source.spx");
    std::fs::write(&path, format::canonical(&program)).unwrap();
    for _ in 0..2 {
        let result =
            interpreter::interpret(&path, "app.main", &[], &InterpreterOptions::default()).unwrap();
        assert!(
            result.envelope.contains("\"value\":\"56\""),
            "{}",
            result.envelope
        );
    }

    let generated = codegen::emit_c(&program).unwrap();
    assert_eq!(generated, codegen::emit_c(&program).unwrap());
    if required_or_available("clang", "SPX_REQUIRE_CLANG") {
        let symbol = crate::native_names::declaration("app.main");
        let probe = format!(
            r#"
int main(void) {{
  for (unsigned int run = 0; run != 2; ++run) {{
    struct spx_status_entry entries[UINT32_C(8)]; struct spx_context context = {{0}};
    if (!spx_context_init(&context, UINT64_C(700) + run, entries, UINT32_C(8), NULL, NULL, NULL)) return 10;
    int64_t value = INT64_C(-777); if ({symbol}(&context, &value) != SPX_STATUS_SUCCESS || value != INT64_C(56)) return 11;
  }} return 0;
}}
"#
        );
        crate::native_probe::run_native_probe(&generated, &probe, "callback runtime");
    }

    let bytes = wasm::emit_module(&program).unwrap();
    assert_eq!(bytes, wasm::emit_module(&program).unwrap());
    let mut indirect = 0usize;
    for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
        if let wasmparser::Payload::CodeSectionEntry(body) = payload.unwrap() {
            for operator in body.get_operators_reader().unwrap() {
                if matches!(operator.unwrap(), wasmparser::Operator::CallIndirect { .. }) {
                    indirect += 1;
                }
            }
        }
    }
    assert!(indirect > 0, "Function Value v1 must retain call_indirect");
    if required_or_available("node", "SPX_REQUIRE_NODE") {
        let fixture = crate::temp_dir::TempDir::new("function-runtime");
        let root = fixture.join("web");
        wasm::build_web(&program, &root).unwrap();
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs");
        let output = Command::new("node")
            .arg(script)
            .arg(&root)
            .arg("56")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "56");
    }
}

#[test]
fn callback_argument_failure_precedes_target_contract_failures_and_public_abi_stays_closed() {
    let declarations = r#"
@id("fv.guarded") fn guarded(value: i64) -> i64 requires value == 0 { value }
@id("fv.post") fn post(value: i64) -> i64 ensures result == 0 { value }
"#;
    let base = SOURCE.replace(
        "@id(\"app.main\")",
        &(declarations.to_owned() + "@id(\"app.main\")"),
    );
    let failures = [
        base.replace(
            "nested(true, nested(false, 42))",
            "let callback = pick(true); callback(1 / 0)",
        ),
        base.replace(
            "nested(true, nested(false, 42))",
            "let callback = guarded; callback(1)",
        ),
        base.replace(
            "nested(true, nested(false, 42))",
            "let callback = post; callback(1)",
        ),
    ];
    let expected = [
        ("semaprax.arithmetic.v1", 4),
        ("semaprax.contract.v1", 1),
        ("semaprax.contract.v1", 2),
    ];
    for (source, (domain, code)) in failures.into_iter().zip(expected) {
        let program = parse(&source, Path::new("function-values-failure.spx")).unwrap();
        let diagnostics = verify::verify(&program);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let fixture = crate::temp_dir::TempDir::new("function-runtime");
        let path = fixture.join("source.spx");
        std::fs::write(&path, format::canonical(&program)).unwrap();
        for _ in 0..3 {
            let result =
                interpreter::interpret(&path, "app.main", &[], &InterpreterOptions::default())
                    .unwrap();
            interpreter::verify_envelope(&result.envelope).unwrap();
            let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
            assert_eq!(envelope["payload"]["outcome"]["kind"], "failed");
            assert_eq!(
                envelope["payload"]["outcome"]["status"]["domain_id"],
                domain
            );
            assert_eq!(envelope["payload"]["outcome"]["status"]["code"], code);
        }
        failure_backends(&program, domain, code);
    }
    assert!(wasm::emit_module_with_scalar_exports(&checked(), &["fv.apply".to_owned()]).is_err());
}

fn failure_backends(program: &semaprax::ast::Program, domain: &str, code: u32) {
    let generated = codegen::emit_c(program).unwrap();
    if required_or_available("clang", "SPX_REQUIRE_CLANG") {
        let probe = format!(
            r#"
#include <string.h>
int main(void) {{
    struct spx_status_entry entries[UINT32_C(32)];
    struct spx_context context = {{0}};
    if (!spx_context_init(&context, UINT64_C(812), entries, UINT32_C(32), NULL, NULL, NULL)) return 1;
    for (unsigned int run=0; run<3; ++run) {{
        int64_t value=INT64_C(0x2525252525252525);
        uint32_t before=context.status_arena.length;
        spx_status_token status=spx_decl_6170702e6d61696e(&context, &value);
        if(status==SPX_STATUS_SUCCESS || value!=INT64_C(0x2525252525252525)) return 2;
        if(spx_status_resolve(&context,status)==NULL) return 3;
        if(strcmp(spx_status_resolve(&context,status)->domain_id,"{domain}")!=0 || spx_status_resolve(&context,status)->code!=UINT32_C({code})) return 4;
        if(context.status_arena.length != before+UINT32_C(1)) return 5;
    }} return 0;
}}
"#
        );
        crate::native_probe::run_native_probe(
            &generated,
            &probe,
            &format!("callback {domain}/{code}"),
        );
    }
    if required_or_available("node", "SPX_REQUIRE_NODE") {
        let fixture = crate::temp_dir::TempDir::new("function-runtime");
        let root = fixture.join("web");
        wasm::build_web(program, &root).unwrap();
        std::fs::write(root.join("package.json"), "{\"type\":\"module\"}\n").unwrap();
        std::fs::write(
            root.join("probe.mjs"),
            format!(
                r#"
import {{readFile}} from 'node:fs/promises';
import {{instantiateBytes,semanticStatus}} from './semaprax.js';
const {{instance}}=await instantiateBytes(await readFile('./app.wasm'));
for(let i=0;i<3;i++){{
 let failed=false;
 try{{instance.exports.semaprax_main();}}catch(error){{
  const status=semanticStatus(error);
  if(status===null || status.domain_id!=={domain:?} || status.code!=={code})throw error;
  failed=true;
 }}
 if(!failed)throw Error('missing expected callback failure');
}}
"#
            ),
        )
        .unwrap();
        let output = Command::new("node")
            .arg("probe.mjs")
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{domain}/{code}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// A callback elsewhere in the file does not forbid ordinary recursion; a
/// cycle that a callable value can enter stays refused (#2955).
#[test]
fn recursion_beside_a_callback_runs_on_every_engine() {
    const APPLY: &str = "module test.beside;\n@id(\"b.apply\") fn apply(callback: fn(i64) -> i64, value: i64) -> i64 { callback(value) }\n@id(\"b.inc\") fn inc(value: i64) -> i64 { value + 1 }\n";
    let accepted = format!(
        "{APPLY}@id(\"b.sum\") fn sum(n: i64) -> i64 {{ if n == 0 {{ 0 }} else {{ n + sum(n - 1) }} }}\n\
         @id(\"b.tail\") fn tail(n: i64, total: i64) -> i64 {{ if n == 0 {{ total }} else {{ tail(n - 1, total + n) }} }}\n\
         @id(\"b.even\") fn even(n: i64) -> bool {{ if n == 0 {{ true }} else {{ odd(n - 1) }} }}\n\
         @id(\"b.odd\") fn odd(n: i64) -> bool {{ if n == 0 {{ false }} else {{ even(n - 1) }} }}\n\
         @id(\"app.main\") fn main() -> i64 {{ let more = 5; let extra = if even(6) {{ 1000 }} else {{ 0 }}; apply(inc, 1) + apply(|x| x + more, 1) * 10 + sum(4) * 100 + tail(20, 0) + extra }}\n"
    );
    let checked = semaprax::check(&accepted, "beside.spx").unwrap();
    let text = format::canonical(&checked);
    let again = semaprax::check(&text, "beside.spx").unwrap();
    assert_eq!(format::canonical(&again), text);
    assert_eq!(
        semaprax::graph::to_json(&checked).unwrap(),
        semaprax::graph::to_json(&again).unwrap()
    );
    super::copy_try_engines::engines_return(&accepted, "beside", 2272);
    for cycle in [
        "@id(\"b.f\") fn f(n: i64) -> i64 { if n == 0 { 1 } else { f(n - 1) } }\n@id(\"app.main\") fn main() -> i64 { apply(f, 3) }",
        "@id(\"b.g\") fn g(n: i64) -> i64 { if n == 0 { 1 } else { h(n - 1) } }\n@id(\"b.h\") fn h(n: i64) -> i64 { g(n) }\n@id(\"b.k\") fn k(n: i64) -> i64 { g(n) }\n@id(\"app.main\") fn main() -> i64 { apply(k, 3) }",
        "@id(\"b.f\") fn f(callback: fn(i64) -> i64, n: i64) -> i64 { if n == 0 { callback(1) } else { f(callback, n - 1) } }\n@id(\"app.main\") fn main() -> i64 { f(inc, 3) }",
    ] {
        let program = semaprax::check(&format!("{APPLY}{cycle}\n"), "beside.spx").unwrap();
        let errors = semaprax::hir::resolve(&program).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("candidate dependencies contain a cycle")),
            "{errors:?}"
        );
    }
}

const RECURSIVE_CALLBACKS: &str = r#"module test.recursive_callbacks;
@id("r.inc") fn inc(value: i64) -> i64 { value + 1 }
@id("r.dec") fn dec(value: i64) -> i64 { value - 1 }
@id("r.before") fn before(value: i64) -> i64 requires value > 2 { value }
@id("r.after") fn after(value: i64) -> i64 ensures result > 2 { value }
@id("r.sum") fn sum(callback: fn(i64) -> i64, n: i64) -> i64 {
    if n <= 0 { 0 } else { callback(n) + sum(callback, n - 1) }
}
@id("r.odds") fn odds(n: i64, callback: fn(i64) -> i64) -> i64 {
    if n > 0 { odds(n - 2, callback) + callback(n) } else { 0 }
}
@id("r.run") fn run(callback: fn(i64) -> i64, n: i64, total: i64) -> i64 {
    if n <= 0 { total } else { run(callback, n - 1, callback(total)) }
}
"#;

fn recursive_callbacks(main: &str) -> String {
    format!("{RECURSIVE_CALLBACKS}@id(\"app.main\") fn main() -> i64 {{ {main} }}\n")
}

fn interpreted(program: &semaprax::ast::Program, options: &InterpreterOptions) -> String {
    let fixture = crate::temp_dir::TempDir::new("recursive-callback");
    let path = fixture.join("source.spx");
    std::fs::write(&path, format::canonical(program)).unwrap();
    let envelope = interpreter::interpret(&path, "app.main", &[], options)
        .unwrap()
        .envelope;
    interpreter::verify_envelope(&envelope).unwrap();
    envelope
}

/// A function may forward one fixed callback to itself below a positive guard
/// (#3818). Each self call still takes a frame, also one in tail position.
#[test]
fn bounded_recursion_carries_a_fixed_callback_on_every_engine() {
    let source = recursive_callbacks(
        "let more = 5; sum(inc, 0) + sum(inc, 0 - 9) + sum(inc, 4) + sum(inc, 4) * 100 \
         + sum(|x: i64| x * more, 3) * 1000 + odds(5, dec) * 100000 + run(inc, 200, 0) * 1000000",
    );
    let checked = semaprax::check(&source, "recursive.spx").unwrap();
    let text = format::canonical(&checked);
    let again = semaprax::check(&text, "recursive.spx").unwrap();
    assert_eq!(format::canonical(&again), text);
    let graph = semaprax::graph::to_json(&checked).unwrap();
    assert_eq!(graph, semaprax::graph::to_json(&again).unwrap());
    semaprax::graph::verify_json(&checked, &graph).unwrap();
    // sum 14, closure 30, odds 4 + 2 + 0, run 200.
    super::copy_try_engines::engines_return(&source, "recursive", 200_631_414);
    // `main`, 255 activations of `sum`: exactly 256 frames.
    super::copy_try_engines::engines_return(
        &recursive_callbacks("sum(inc, 254)"),
        "recursive-deepest",
        32_639,
    );
}

#[test]
fn recursive_callback_failures_and_limits_agree_on_every_engine() {
    for (main, code) in [("sum(before, 4)", 1), ("sum(after, 4)", 2)] {
        let program = semaprax::check(&recursive_callbacks(main), "recursive.spx").unwrap();
        let envelope: serde_json::Value =
            serde_json::from_str(&interpreted(&program, &InterpreterOptions::default())).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        assert_eq!(outcome["kind"], "failed", "{main}: {outcome}");
        assert_eq!(outcome["status"]["domain_id"], "semaprax.contract.v1");
        assert_eq!(outcome["status"]["code"], code);
        failure_backends(&program, "semaprax.contract.v1", code);
    }
    for main in ["sum(inc, 255)", "run(inc, 255, 0)"] {
        let program = semaprax::check(&recursive_callbacks(main), "recursive.spx").unwrap();
        let envelope = interpreted(&program, &InterpreterOptions::default());
        assert!(
            envelope.contains("\"outcome\":{\"kind\":\"call_depth_exceeded\"}"),
            "{main}: {envelope}"
        );
        failure_backends(&program, "semaprax.runtime.v1", 1);
    }
    let program = semaprax::check(&recursive_callbacks("sum(inc, 200)"), "recursive.spx").unwrap();
    let envelope = interpreted(&program, &InterpreterOptions::new(65_536, 40).unwrap());
    assert!(
        envelope.contains("\"outcome\":{\"kind\":\"fuel_exhausted\"}"),
        "{envelope}"
    );
}

#[test]
fn unproved_recursion_with_a_callback_stays_refused() {
    let body = |body: &str| {
        format!("@id(\"r.f\") fn f(callback: fn(i64) -> i64, n: i64) -> i64 {{ {body} }}\n")
    };
    let over = |text: &str| (body(text), "f(inc, 3)");
    for (functions, main) in [
        // No positive guard over the self call.
        over("if n == 0 { 0 } else { f(callback, n - 1) }"),
        over("if n <= 0 { f(callback, n - 1) } else { 0 }"),
        over("if n <= 1 { 0 } else { f(callback, n - 1) }"),
        over("f(callback, n - 1)"),
        // No proved decrease.
        over("if n <= 0 { 0 } else { f(callback, n) }"),
        over("if n <= 0 { 0 } else { f(callback, n + 1) }"),
        over("if n <= 0 { 0 } else { f(callback, n - 0) }"),
        over("if n <= 0 { 0 } else { f(callback, n - n) }"),
        over("if n <= 0 { 0 } else { f(callback, n - 1) + f(callback, n) }"),
        // The callback is not fixed.
        over("if n <= 0 { 0 } else { f(dec, n - 1) }"),
        over("if n <= 0 { 0 } else { let other = callback; f(other, n - 1) }"),
        // A longer cycle, through a helper or through the callback.
        (
            body("if n <= 0 { 0 } else { g(callback, n - 1) }")
                + "@id(\"r.g\") fn g(callback: fn(i64) -> i64, n: i64) -> i64 { f(callback, n) }\n",
            "f(inc, 3)",
        ),
        (
            body("if n <= 0 { 0 } else { callback(n) + f(callback, n - 1) }")
                + "@id(\"r.back\") fn back(n: i64) -> i64 { f(inc, n) }\n",
            "f(back, 3)",
        ),
        (
            body("if n <= 0 { 0 } else { callback(n) + f(callback, n - 1) }")
                + "@id(\"r.back\") fn back(n: i64) -> i64 { f(inc, n) }\n",
            "f(|x: i64| back(x), 3)",
        ),
    ] {
        let source = recursive_callbacks(main)
            .replace("@id(\"app.main\")", &(functions + "@id(\"app.main\")"));
        let program = semaprax::check(&source, "unproved.spx").unwrap();
        let errors = semaprax::hir::resolve(&program).unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == "SPX-H006"
                && error
                    .message
                    .contains("candidate dependencies contain a cycle")),
            "{source}\n{errors:?}"
        );
        assert!(codegen::emit_c(&program).is_err(), "{source}");
        assert!(wasm::emit_module(&program).is_err(), "{source}");
    }
}

const LOOP_CALLBACKS: &str = r#"module test.loop_callbacks;

@id("c.inc")
fn inc(value: i64) -> i64
{
    value + 1
}

@id("c.apply")
fn apply(callback: fn(i64) -> i64, value: i64) -> i64
{
    callback(value)
}

@id("c.twice")
fn twice(callback: fn(i64) -> i64, value: i64) -> i64
{
    callback(callback(value))
}

@id("c.named")
fn named() -> i64
{
    let mut total = 0;
    for i in 0..4 {
        total += apply(inc, i);
    }
    total
}

@id("c.scaled")
fn scaled(k: i64) -> i64
{
    let mut total = 0;
    for i in 0..4 {
        if i == 1 { continue; }
        total += apply(|x: i64| x * k, i);
    }
    total
}

@id("c.held")
fn held(limit: i64) -> i64
{
    let step = inc;
    let mut total = 0;
    let mut i = 0;
    while i < 10 {
        i += 1;
        let next = twice(step, total);
        if next > limit { break; }
        total = twice(|x: i64| x + i, next);
    }
    total
}

@id("app.main")
fn main() -> i64
{
    named() + scaled(3) * 100 + held(40) * 10000
}
"#;

/// A loop body may pass a function value over Copy scalars to a call: a named
/// function, a closure, or a name that holds one. Such a value owns nothing,
/// so the iteration has nothing to release. Until now the call was `SPX-T252`
/// and had to move into a helper function, which ran on every engine.
#[test]
fn a_loop_body_passes_a_callback_on_every_engine() {
    // named 10, scaled 15, held 40.
    super::copy_try_engines::engines_return(LOOP_CALLBACKS, "loop-callbacks", 401_510);
}

#[test]
fn recursive_callback_target_substitution_is_rejected_before_emission() {
    use semaprax::hir::{self, DeclarationId, ResolvedExprKind};
    let checked = semaprax::check(&recursive_callbacks("sum(inc, 3)"), "forged.spx").unwrap();
    for target in ["missing.target", "r.sum"] {
        let mut program = hir::resolve(&checked).unwrap();
        hir::validate(&program).unwrap();
        let entry = program
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == "app.main")
            .unwrap();
        let ResolvedExprKind::Block { tail, .. } = &mut entry.body.kind else {
            panic!("entry block")
        };
        let ResolvedExprKind::Call { args, .. } = &mut tail.kind else {
            panic!("sum call")
        };
        args[0].kind = ResolvedExprKind::FunctionReference {
            target: DeclarationId::new(target),
        };
        assert_eq!(hir::validate(&program).unwrap_err().code, "SPX-H006");
        assert!(semaprax::codegen::emit_hir_c(&program).is_err());
        assert!(semaprax::wasm::emit_resolved_module(&program).is_err());
    }
}
