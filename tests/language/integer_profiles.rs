//! GAP-07/GAP-10: exact conversion and checked remainder parity.
use super::owned_string_loops_v1::support::Fixture;
use semaprax::{format, graph, hir, interpreter, parse, verify, wasm};
use std::path::Path;
use std::process::Command;

const SOURCE: &str = r#"module test.integer_profiles;
@id("numeric.rem32") fn rem32(a: i32, b: i32) -> i32 { a % b }
@id("numeric.rem8") fn rem8(a: u8, b: u8) -> u8 { a % b }
@id("numeric.accept255") fn accept255(value: i64) -> i64
    requires value == i64_from_u8(255u8)
    ensures result == i64_from_u8(255u8)
{ value }
@id("numeric.argument") fn argument() -> i64 { accept255(i64_from_i32(255i32)) }
@id("numeric.all") fn all() -> i64 {
    let mut byte = 0u8;
    let mut counter = 0;
    let mut failures = 0;
    while counter <= 255 {
        failures = failures + if i64_from_u8(byte) == counter && usize_from_u8(byte) == usize_from_i64(counter) && u8_from_i64(counter) == byte { 0 } else { 1 };
        byte = if byte < 255u8 { byte + 1u8 } else { byte };
        counter = counter + 1;
        0
    }
    let signed = i64_from_i32(-2147483648i32) == -2147483648 && i64_from_i32(2147483647i32) == 2147483647 && i64_from_i32(-1i32) == -1 && i64_from_i32(0i32) == 0 && i64_from_i32(1i32) == 1;
    let sizes = i64_from_usize(0usize) == 0 && i64_from_usize(9223372036854775807usize) == 9223372036854775807 && usize_from_i64(9223372036854775807) == 9223372036854775807usize;
    let bytes = i64_from_u8(u8_from_i64(0)) == 0 && i64_from_u8(u8_from_i64(255)) == 255;
    let chars = char_from_u8(0u8) == '\0' && char_from_u8(65u8) == 'A' && char_from_u8(255u8) == 'ÿ';
    let remainders = rem32(-7i32, rem32(7i32, 4i32)) == -1i32 && rem8(255u8, 16u8) == 15u8 && rem8(0u8, 1u8) == 0u8 && rem32(2147483647i32, 1i32) == 0i32;
    failures + if signed && sizes && bytes && chars && remainders { 0 } else { 1 }
}
@id("numeric.negative") fn negative() -> i64 { let invalid = usize_from_i64(-1); 1 }
@id("numeric.large") fn large() -> i64 { i64_from_usize(9223372036854775808usize) }
@id("numeric.byte_negative") fn byte_negative() -> i64 { let invalid = u8_from_i64(-1); 1 }
@id("numeric.byte_large") fn byte_large() -> i64 { let invalid = u8_from_i64(256); 1 }
@id("numeric.rem32zero") fn rem32zero() -> i64 { let invalid = rem32(3i32, 0i32); 1 }
@id("numeric.rem32overflow") fn rem32overflow() -> i64 { let invalid = rem32(-2147483648i32, -1i32); 1 }
@id("numeric.rem8zero") fn rem8zero() -> i64 { let invalid = rem8(3u8, 0u8); 1 }
@id("app.main") fn main() -> i64 { all() }
"#;

const CASES: &[(&str, &str)] = &[
    ("numeric.all", "ok|0"),
    ("numeric.argument", "ok|255"),
    ("numeric.negative", "semaprax.convert.v1|1"),
    ("numeric.large", "semaprax.convert.v1|1"),
    ("numeric.byte_negative", "semaprax.convert.v1|1"),
    ("numeric.byte_large", "semaprax.convert.v1|1"),
    ("numeric.rem32zero", "semaprax.arithmetic.v1|6"),
    ("numeric.rem32overflow", "semaprax.arithmetic.v1|7"),
    ("numeric.rem8zero", "semaprax.arithmetic.v1|6"),
];

const OWNED_FAILURE_SOURCE: &str = r#"module test.integer_owned_failure;
@id("numeric.owned_rem32") fn owned_rem32(a: i32, b: i32) -> i32 { a % b }
@id("numeric.live_bytes") fn live_bytes() -> i64 {
    let live = bytes_zeroed(4usize);
    let invalid = usize_from_i64(-1);
    if byte_len(bytes_as_slice(live)) == invalid { 1 } else { 0 }
}
@id("numeric.live_byte_negative") fn live_byte_negative() -> i64 {
    let live = bytes_zeroed(4usize);
    let invalid = u8_from_i64(-1);
    if byte_len(bytes_as_slice(live)) == usize_from_u8(invalid) { 1 } else { 0 }
}
@id("numeric.live_rem32overflow") fn live_rem32overflow() -> i64 {
    let live = bytes_zeroed(4usize);
    let left = -2147483648i32;
    let right = -1i32;
    let invalid = owned_rem32(left, right);
    if byte_len(bytes_as_slice(live)) == usize_from_i64(i64_from_i32(invalid)) { 1 } else { 0 }
}
@id("app.main") fn main() -> i64 { live_bytes() }
"#;

const OWNED_FAILURE_CASES: &[(&str, &str)] = &[
    ("numeric.live_bytes", "semaprax.convert.v1|1"),
    ("numeric.live_byte_negative", "semaprax.convert.v1|1"),
    ("numeric.live_rem32overflow", "semaprax.arithmetic.v1|7"),
];

fn checked_program(source: &str) -> semaprax::ast::Program {
    let program = parse(source, Path::new("integer-profiles.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(
        diagnostics.iter().all(|d| !d.severity.is_error()),
        "{diagnostics:?}"
    );
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, Path::new("canonical.spx")).unwrap();
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    hir::resolve(&program).unwrap();
    program
}

fn parity_cases(source: &str, cases: &[(&str, &str)], public_exports: bool) {
    parity_cases_with_internal_strings(source, cases, public_exports, false);
}

fn parity_cases_with_internal_strings(
    source: &str,
    cases: &[(&str, &str)],
    public_exports: bool,
    internal_strings: bool,
) {
    let program = checked_program(source);
    let mut fixture = Fixture::new(source);
    let mut expected = String::new();
    for (id, observation) in cases {
        let interpret = if internal_strings {
            interpreter::internal_strings::interpret
        } else {
            interpreter::interpret
        };
        let result = interpret(
            &fixture.source,
            id,
            &[],
            &interpreter::InterpreterOptions::default(),
        )
        .unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        let outcome = &envelope["payload"]["outcome"];
        let actual = if result.returned {
            format!("ok|{}", outcome["value"].as_str().unwrap())
        } else {
            format!(
                "{}|{}",
                outcome["status"]["domain_id"].as_str().unwrap(),
                outcome["status"]["code"]
            )
        };
        assert_eq!(actual, *observation, "{id}: {}", result.envelope);
        expected.push_str(&format!("{id}|{observation}\n"));
    }
    let generated = semaprax::codegen::emit_c(&program).unwrap();
    let mut probe = format!("{}\n{generated}\nint main(void) {{ if(!fixture_binary_stdout()) return 90; struct spx_status_entry entries[32]; struct spx_context context={{0}}; if (!spx_context_init(&context,19,entries,32,NULL,NULL,NULL)) return 91;\n", include_str!("../support/native_fixture_stdio.c"));
    for (id, _) in cases {
        let symbol = crate::native_names::declaration(id);
        probe.push_str(&format!(r#"{{ int64_t value=INT64_MAX; spx_status_token token={symbol}(&context,&value);
if(token==0) printf("{id}|ok|%lld\n",(long long)value);
else {{ if(value!=INT64_MAX) return 92; const struct spx_normalized_status *status=spx_status_resolve(&context,token); if(!status)return 93; printf("{id}|%s|%u\n",status->domain_id,(unsigned)status->code); }} }}
"#));
    }
    probe.push_str("return 0; }\n");
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), expected);
    }
    if !public_exports {
        for (id, observation) in cases {
            let name = &program
                .functions
                .iter()
                .find(|function| function.stable_id == *id)
                .unwrap()
                .name;
            let prefix = source.rsplit_once("@id(\"app.main\")").unwrap().0;
            let selected = checked_program(&format!(
                "{prefix}@id(\"app.main\") fn main() -> i64 {{ {name}() }}"
            ));
            let web = fixture.root.join("web");
            if internal_strings {
                // Exercise standalone host handles here, then execute the
                // package with its own Web loader and the same status below.
                let resolved = semaprax::hir::resolve(&selected).unwrap();
                let bytes = wasm::emit_resolved_module(&resolved).unwrap();
                assert_eq!(wasm::emit_resolved_module(&resolved).unwrap(), bytes);
                wasmparser::Validator::new().validate_all(&bytes).unwrap();
                let path = fixture.write("private-strings.wasm", bytes);
                let (domain, code, value) = if let Some(value) = observation.strip_prefix("ok|") {
                    ("ok", "0", value)
                } else {
                    let (domain, code) = observation.split_once('|').unwrap();
                    (domain, code, "0")
                };
                crate::probes::assert_scalar_view(&path, code, value, domain, id);
            }
            wasm::build_web(&selected, &web).unwrap();
            std::fs::write(web.join("package.json"), "{\"type\":\"module\"}").unwrap();
            // The staged call holds the original text and its argument copy
            // until the conversion fails. Reusing the exact peak catches leaks.
            let entries = if *id == "scalar.staged_failure" { 2 } else { 1 };
            let runner = fixture.write("runner.mjs", format!(r#"import {{ readFile }} from 'node:fs/promises';
import {{ instantiateBytes, semanticStatus }} from './web/semaprax.js';
const moduleBytes=await readFile(new URL('./web/app.wasm',import.meta.url));
if ({entries} > 1) {{
  const {{instance:short}}=await instantiateBytes(moduleBytes,{{maxOwnedByteEntries:{entries}-1}});
  const {{throws}}=await import('node:assert/strict');
  throws(()=>short.exports.semaprax_main(), /owned Bytes live entry limit exceeded/);
}}
const {{instance}}=await instantiateBytes(moduleBytes,{{maxOwnedByteEntries:{entries}}});
for(let repeat=0;repeat<2;repeat++) {{
  let result;
  try {{ result='ok|'+instance.exports.semaprax_main(); }}
  catch(error) {{ const status=semanticStatus(error); if(!status)throw error; result=status.domain_id+'|'+status.code; }}
  if(result!=={expected})throw Error('wrong result: '+result);
}}
"#, expected=serde_json::to_string(observation).unwrap()));
            let output = Command::new("node")
                .arg(runner)
                .output()
                .expect("Node required for integer profile");
            assert!(
                output.status.success(),
                "{id}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            std::fs::remove_dir_all(web).unwrap();
        }
    } else {
        let exports = cases
            .iter()
            .map(|(id, _)| (*id).to_owned())
            .collect::<Vec<_>>();
        let web = fixture.root.join("web");
        wasm::build_web_with_scalar_exports(&program, &web, &exports).unwrap();
        let ids = serde_json::to_string(&exports).unwrap();
        let runner = fixture.write("runner.mjs", format!(r#"import {{ readFile }} from 'node:fs/promises';
import {{ instantiateBytes }} from './web/semaprax.bindings.js';
const runtime=await instantiateBytes(await readFile(new URL('./web/app.wasm',import.meta.url)));
for (const id of {ids}) {{
  for(let repeat=0;repeat<2;repeat++) {{
    const result=runtime.call(id);
    if(repeat===0) console.log(id+'|'+(result.ok?'ok|'+result.value:result.status.domain_id+'|'+result.status.code));
  }}
}}
"#));
        let output = Command::new("node")
            .arg(runner)
            .output()
            .expect("Node required for integer profile");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
        std::fs::remove_dir_all(web).unwrap();
    }
    fixture.cleanup();
}

fn parity(source: &str, public_exports: bool) {
    parity_cases(source, CASES, public_exports);
}

#[test]
fn integer_profiles_agree_on_scalar_and_aggregate_backends() {
    let graph = graph::to_json(&checked_program(SOURCE)).unwrap();
    for callee in ["core.num.u8_from_i64", "core.num.char_from_u8"] {
        assert!(
            graph.contains(&format!("\"callee\":\"{callee}\"")),
            "{callee}"
        );
    }
    parity(SOURCE, true);
    let aggregate = SOURCE.replace("module test.integer_profiles;", "module test.integer_profiles;\n@id(\"force.record\") record Force { @id(\"force.record.value\") value: i64, }");
    parity(&aggregate, false);
}

#[test]
fn checked_numeric_failures_finalize_an_unrelated_live_bytes_owner() {
    let resolved = hir::resolve(&checked_program(OWNED_FAILURE_SOURCE)).unwrap();
    for id in [
        "numeric.live_bytes",
        "numeric.live_byte_negative",
        "numeric.live_rem32overflow",
    ] {
        let function = resolved
            .functions
            .iter()
            .find(|function| function.id.as_str() == id)
            .unwrap();
        let hir::ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
            panic!("numeric failure witness must remain a block")
        };
        let live = statements
            .iter()
            .find_map(|statement| match statement {
                hir::ResolvedStatement::Let { binding, .. } if binding.name == "live" => {
                    Some(&binding.id)
                }
                _ => None,
            })
            .expect("numeric failure witness keeps its live Bytes binding");
        assert!(function.cleanup_plan.exits.iter().any(|exit| {
            matches!(
                exit.continuation,
                semaprax::cleanup_plan::ExitContinuation::ReturnFailure { .. }
            ) && exit.finalize_in_order.iter().any(|action| {
                matches!(
                    &action.source.storage,
                    semaprax::cleanup_plan::StorageId::Value(value) if value == live
                ) && action.source.projections.is_empty()
            })
        }));
    }
    parity_cases(OWNED_FAILURE_SOURCE, OWNED_FAILURE_CASES, false);
}

#[test]
fn integer_profile_types_and_forged_results_fail_closed() {
    let internal_usize = checked_program(
        r#"module test.internal_usize;
@id("numeric.publicsize") fn publicsize() -> usize { usize_from_u8(255u8) }
@id("app.main") fn main() -> i64 { i64_from_usize(publicsize()) }
"#,
    );
    let refused =
        wasm::emit_module_with_scalar_exports(&internal_usize, &["numeric.publicsize".to_owned()])
            .expect_err("integer profile preserves the public scalar ABI's usize refusal");
    assert_eq!(refused.code, "SPX-W115");
    for (expression, code) in [
        ("i64_from_u8(1)", "SPX-T205"),
        ("i64_from_i32(1u8)", "SPX-T205"),
        ("usize_from_u8(1i32)", "SPX-T205"),
        ("u8_from_i64(1u8)", "SPX-T205"),
        ("char_from_u8(1)", "SPX-T205"),
        ("u8_from_i64()", "SPX-T204"),
        ("char_from_u8(1u8, 2u8)", "SPX-T204"),
    ] {
        let source = format!("module test.invalid; @id(\"app.main\") fn main() -> i64 {{ let value = {expression}; 0 }}");
        let program = parse(&source, "invalid.spx").unwrap();
        assert!(
            verify::verify(&program).iter().any(|d| d.code == code),
            "{expression}"
        );
    }
    for expression in ["1i32 % 1u8", "1.0 % 2.0"] {
        let source = format!("module test.invalid; @id(\"app.main\") fn main() -> i64 {{ let value = {expression}; 0 }}");
        let program = parse(&source, "invalid.spx").unwrap();
        assert!(
            verify::verify(&program)
                .iter()
                .any(|d| d.severity.is_error()),
            "{expression}"
        );
    }
    let source = "module test.forged; @id(\"app.main\") fn main() -> i64 { i64_from_u8(255u8) }";
    let resolved = hir::resolve(&checked_program(source)).unwrap();
    let mut forged_result = resolved.clone();
    let function = forged_result
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "app.main")
        .unwrap();
    let hir::ResolvedExprKind::Block { tail, .. } = &mut function.body.kind else {
        panic!("block expected")
    };
    tail.ty = hir::ResolvedType::Usize;
    assert!(hir::validate(&forged_result).is_err());

    let mut forged_operand = resolved;
    let function = forged_operand
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "app.main")
        .unwrap();
    let hir::ResolvedExprKind::Block { tail, .. } = &mut function.body.kind else {
        panic!("block expected")
    };
    let hir::ResolvedExprKind::Call { args, .. } = &mut tail.kind else {
        panic!("conversion call expected")
    };
    args[0].ty = hir::ResolvedType::I64;
    assert!(hir::validate(&forged_operand).is_err());

    let remainder = checked_program(
        r#"module test.forged_remainder;
@id("numeric.remainder") fn remainder() -> i64 { let value = 7i32 % 2i32; 0 }
@id("app.main") fn main() -> i64 { remainder() }
"#,
    );
    let mut forged_remainder = hir::resolve(&remainder).unwrap();
    let function = forged_remainder
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == "numeric.remainder")
        .unwrap();
    let hir::ResolvedExprKind::Block { statements, .. } = &mut function.body.kind else {
        panic!("block expected")
    };
    let hir::ResolvedStatement::Let { binding, value, .. } = &mut statements[0] else {
        panic!("let expected")
    };
    binding.ty = hir::ResolvedType::U8;
    value.ty = hir::ResolvedType::U8;
    assert!(hir::validate(&forged_remainder).is_err());
}

fn assert_refusals(cases: &[(&str, &str)]) {
    for (expression, code) in cases {
        let source = format!("module test.invalid; @id(\"app.main\") fn main() -> i64 {{ let value = {expression}; 0 }}");
        let program = parse(&source, "invalid.spx").unwrap();
        let diagnostics = verify::verify(&program);
        assert!(
            diagnostics.iter().any(|d| d.code == *code),
            "{expression}: {diagnostics:?}"
        );
    }
}

#[test]
fn numeric_function_calls_bind_their_graph_and_refuse_forged_operands() {
    for (call, id) in [
        ("i64_bit_and(4, 4)", "i64_bit_and"),
        ("i64_bit_or(4, 4)", "i64_bit_or"),
        ("i64_bit_xor(4, 4)", "i64_bit_xor"),
        ("i64_bit_not(4)", "i64_bit_not"),
        ("i64_shl(4, 4)", "i64_shl"),
        ("i64_shr(4, 4)", "i64_shr"),
        ("i64_ushr(4, 4)", "i64_ushr"),
        ("f64_sqrt(4.0)", "f64_sqrt"),
        ("f64_floor(4.0)", "f64_floor"),
        ("f64_ceil(4.0)", "f64_ceil"),
        ("f64_trunc(4.0)", "f64_trunc"),
        ("f64_abs(4.0)", "f64_abs"),
        ("i64_min(4, 4)", "i64_min"),
        ("i64_max(4, 4)", "i64_max"),
        ("i64_abs(4)", "i64_abs"),
    ] {
        let program = checked_program(&format!(
            "module test.forged; @id(\"app.main\") fn main() -> i64 {{ let value = {call}; 0 }}"
        ));
        let graph = graph::to_json(&program).unwrap();
        graph::verify_json(&program, &graph).unwrap();
        assert!(graph.contains(&format!("\"callee\":\"core.num.{id}\"")));
        let mut forged = hir::resolve(&program).unwrap();
        let function = forged
            .functions
            .iter_mut()
            .find(|function| function.id.as_str() == "app.main")
            .unwrap();
        let hir::ResolvedExprKind::Block { statements, .. } = &mut function.body.kind else {
            panic!("block expected")
        };
        let hir::ResolvedStatement::Let { value, .. } = &mut statements[0] else {
            panic!("let expected")
        };
        let hir::ResolvedExprKind::Call { args, .. } = &mut value.kind else {
            panic!("numeric call expected")
        };
        args[0].ty = hir::ResolvedType::U8;
        assert!(hir::validate(&forged).is_err(), "{call}");
    }
}

#[path = "integer_profiles/bit_operators.rs"]
mod bit_operators;
#[path = "integer_profiles/bitwise.rs"]
mod bitwise;
#[path = "integer_profiles/char_codes.rs"]
mod char_codes;
#[path = "integer_profiles/float_functions.rs"]
mod float_functions;
#[path = "integer_profiles/ordering.rs"]
mod ordering;
#[path = "integer_profiles/unicode_scalar.rs"]
mod unicode_scalar;

/// Every checked operation of every integer type over boundary operands: one
/// function per type and operation accepts all pairs that have a result, and
/// each selected failing pair has its own function. Expected values come from `i128`.
fn checked_operations() -> (String, Vec<(String, String)>) {
    const MIN: i128 = i64::MIN as i128;
    const MAX: i128 = i64::MAX as i128;
    // Products around 2^32 cross the bound of the 64-bit fast path.
    const WIDE: i128 = 3_037_000_500;
    let types: [(&str, &str, i128, i128, &[i128]); 4] = [
        (
            "i64",
            "",
            MIN,
            MAX,
            &[
                MIN,
                MIN + 1,
                -WIDE,
                -(1 << 31),
                -2,
                -1,
                0,
                1,
                2,
                1 << 31,
                WIDE,
                MAX - 1,
                MAX,
            ],
        ),
        (
            "i32",
            "i32",
            i32::MIN as i128,
            i32::MAX as i128,
            &[
                i32::MIN as i128,
                -46341,
                -1,
                0,
                1,
                2,
                46341,
                i32::MAX as i128,
            ],
        ),
        ("u8", "u8", 0, 255, &[0, 1, 2, 15, 16, 17, 255]),
        (
            "usize",
            "usize",
            0,
            u64::MAX as i128,
            &[0, 1, 2, (1 << 32) - 1, 1 << 32, u64::MAX as i128],
        ),
    ];
    let mut functions = String::new();
    let mut cases = Vec::new();
    for (ty, suffix, low, high, values) in types {
        for (name, op) in [
            ("add", "+"),
            ("sub", "-"),
            ("mul", "*"),
            ("div", "/"),
            ("rem", "%"),
            ("neg", "-"),
        ] {
            let unary = name == "neg";
            if unary && low == 0 {
                continue;
            }
            let callee = format!("{name}_{ty}");
            functions.push_str(&if unary {
                format!("@id(\"op.{callee}\") fn {callee}(a: {ty}) -> {ty} {{ -a }}\n")
            } else {
                format!(
                    "@id(\"op.{callee}\") fn {callee}(a: {ty}, b: {ty}) -> {ty} {{ a {op} b }}\n"
                )
            });
            let mut accepted = String::new();
            let mut failed = 0;
            for &a in values {
                for &b in if unary { &values[..1] } else { values } {
                    let (value, code) = match name {
                        "add" => (Some(a + b), 1),
                        "sub" => (Some(a - b), 2),
                        "mul" => (a.checked_mul(b), 3),
                        "div" => (a.checked_div(b), if b == 0 { 4 } else { 5 }),
                        // The remainder fails where the quotient has no result.
                        "rem" if b == -1 && a == low => (None, 7),
                        "rem" => (a.checked_rem(b), 6),
                        _ => (Some(-a), 8),
                    };
                    let call = if unary {
                        format!("{callee}({a}{suffix})")
                    } else {
                        format!("{callee}({a}{suffix}, {b}{suffix})")
                    };
                    if let Some(value) = value.filter(|value| (low..=high).contains(value)) {
                        accepted.push_str(&format!(
                            "    wrong = wrong + if {call} == {value}{suffix} {{ 0 }} else {{ 1 }};\n"
                        ));
                    } else if failed < 3 || a == b {
                        functions.push_str(&format!(
                            "@id(\"case.{callee}_{failed}\") fn case_{callee}_{failed}() -> i64 {{ let invalid = {call}; 1 }}\n"
                        ));
                        cases.push((
                            format!("case.{callee}_{failed}"),
                            format!("semaprax.arithmetic.v1|{code}"),
                        ));
                        failed += 1;
                    }
                }
            }
            assert!(failed > 0, "{callee}");
            functions.push_str(&format!(
                "@id(\"case.{callee}\") fn case_{callee}() -> i64 {{\n    let mut wrong = 0;\n{accepted}    wrong\n}}\n"
            ));
            cases.push((format!("case.{callee}"), "ok|0".to_owned()));
        }
    }
    (functions, cases)
}

#[test]
fn checked_operations_select_one_result_or_failure_on_every_engine() {
    let (functions, cases) = checked_operations();
    let source = format!(
        "module test.checked_operations;\n{functions}@id(\"app.main\") fn main() -> i64 {{ case_add_i64() }}\n"
    );
    let cases = cases
        .iter()
        .map(|(id, observation)| (id.as_str(), observation.as_str()))
        .collect::<Vec<_>>();
    // A package exports at most 32 functions.
    for group in cases.chunks(32) {
        parity_cases(&source, group, true);
    }
}

#[test]
fn accepted_wasm_operations_never_call_the_host() {
    let (functions, cases) = checked_operations();
    let accepted = cases
        .iter()
        .filter(|(_, observation)| observation == "ok|0")
        .map(|(id, _)| format!("case_{}()", id.strip_prefix("case.").unwrap()))
        .collect::<Vec<_>>()
        .join(" + ");
    let program = checked_program(&format!(
        "module test.checked_operations;\n{functions}@id(\"app.main\") fn main() -> i64 {{ {accepted} }}\n"
    ));
    let bytes = wasm::emit_module(&program).unwrap();
    wasmparser::Validator::new().validate_all(&bytes).unwrap();
    let mut fixture = Fixture::new("");
    let module = fixture.write("case.wasm", bytes);
    let runner = fixture.write(
        "case.mjs",
        r#"import { readFile } from 'node:fs/promises';
const module = await WebAssembly.compile(await readFile(process.argv[2]));
const env = Object.fromEntries(WebAssembly.Module.imports(module).map(({ name }) =>
  [name, () => { throw Error(`host call ${name}`); }]));
process.stdout.write(String((await WebAssembly.instantiate(module, { env })).exports.semaprax_main()));
"#,
    );
    let output = Command::new("node")
        .arg(runner)
        .arg(module)
        .output()
        .expect("Node required for integer profile");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"0");
    fixture.cleanup();
}

#[test]
fn checked_u32_preserves_unsigned_order_carry_and_first_status() {
    const PROGRAM: &str = r#"module test.words;
@id("words.add") fn add(a:u32,b:u32)->u32 { a + b }
@id("words.next") fn next(n:u32)->u32
    requires n < 4294967295u32
    ensures result == n + 1u32
{ n + 1u32 }
@id("words.high") fn high()->i64 {
    let edge = next(2147483647u32);
    let largest = next(4294967294u32);
    if edge > 2147483647u32 && edge >= 2147483648u32 &&
       0u32 < edge && largest <= 4294967295u32 &&
       add(0u32, largest) == 4294967295u32 && edge != largest { 42 } else { -1 }
}
@id("words.carry") fn carry()->i64 {
    let bad = add(4294967295u32, 1u32);
    0
}
@id("words.both") fn both()->i64 {
    let bad = add(add(2147483648u32, 2147483648u32), next(4294967295u32));
    0
}
@id("words.lazy") fn lazy()->i64 {
    if true || add(4294967295u32, 1u32) == 0u32 { 23 } else { -1 }
}
@id("app.main") fn main()->i64 { high() }
"#;
    let cases = [
        ("words.high", "ok|42"),
        ("words.carry", "semaprax.arithmetic.v1|1"),
        ("words.both", "semaprax.arithmetic.v1|1"),
        ("words.lazy", "ok|23"),
    ];
    let program = checked_program(PROGRAM);
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains(r#""kind":"uint32","value":4294967295"#));
    assert!(graph.contains(r#""kind":"primitive","name":"u32""#));
    let refusal = wasm::emit_resolved_module_with_scalar_exports(
        &hir::resolve(&program).unwrap(),
        &["words.add".to_owned()],
    )
    .unwrap_err();
    assert_eq!(refusal.code, "SPX-W115");
    parity_cases(PROGRAM, &cases, true);
    let aggregate = PROGRAM.replace("module test.words;", "module test.words;\n@id(\"words.force\") record Force { @id(\"words.force.value\") value: i64, }");
    parity_cases(&aggregate, &cases, false);
}
