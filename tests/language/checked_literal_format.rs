//! Closed source, graph, ownership and backend gate for literal formatting.
use super::owned_string_loops_v1::support::Fixture;
use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::wasm::internal_strings::{emit_module, InternalStringOptions};
use semaprax::{codegen, format, graph, hir, parse, verify, wasm};
use std::path::Path;
use std::process::Command;

const SOURCE: &str = r#"
module test.checked_literal_format;

@id("format.success")
fn success() -> i64 {
    let mut n = 7;
    let first = "left";
    let second = "right";
    let rendered = string_format("{}{{}}:{}:{}{}", n, { n = 9; true }, first, second);
    if rendered == "7{}:true:leftright" && n == 9 { 7 } else { 0 }
}

@id("format.failure")
fn failure() -> i64 {
    let first = "a";
    let second = "b";
    let rendered = string_format("{}{}", first, second);
    string_len(rendered)
}

@id("app.main")
fn main() -> i64 { success() }
"#;

#[test]
fn checked_literal_format_round_trips_and_projects_raw_template() {
    let program = parse(SOURCE, Path::new("literal-format.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    let again = parse(&canonical, Path::new("literal-format-canonical.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains("\"kind\":\"literal_format\""), "{graph}");
    assert!(graph.contains("\"template\":\"{}{{}}:{}:{}{}\""), "{graph}");
    graph::verify_json(&program, &graph).unwrap();
    let c = codegen::emit_c(&program).unwrap();
    assert!(c.contains("#include <inttypes.h>\n#define SPX_FORMAT_STATUS_DOMAIN_V1"));
    // One request for the whole result, and no text for a piece.
    assert_eq!(c.matches("spx_status = spx_format_pieces_v1(").count(), 2);
    assert!(!c.contains("spx_format_join_v1"));
}

#[test]
fn checked_literal_format_refuses_nonliteral_grammar_count_and_type() {
    assert!(semaprax::check(
        "module test.format_float; @id(\"main\") fn main()->i64 { string_len(string_format(\"{}\", 1.0)) }",
        "literal-format-float.spx",
    ).is_ok());
    assert!(semaprax::check(
        r#"module test.format_list; @id("main") fn main()->i64 { string_len(string_format("{}", [1, 2])) }"#,
        "literal-format-list.spx",
    ).is_ok());
    for (body, code, phrase) in [
        (
            "let template = \"{}\"; string_len(string_format(template, 1))",
            "SPX-T204",
            "compile-time string literal",
        ),
        (
            "string_len(string_format(\"{name}\", 1))",
            "SPX-T204",
            "permits only",
        ),
        (
            "string_len(string_format(\"{}{}\", 1))",
            "SPX-T204",
            "fields",
        ),
        (
            "string_len(string_format(\"{}\", bytes_zeroed(2usize)))",
            "SPX-T205",
            "must be i64",
        ),
    ] {
        let source =
            format!("module test.format_refusal; @id(\"app.main\") fn main() -> i64 {{ {body} }}");
        let program = parse(&source, Path::new("literal-format-refusal.spx")).unwrap();
        let diagnostics = verify::verify(&program);
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == code && diagnostic.message.contains(phrase)),
            "{diagnostics:?}"
        );
    }
}

#[test]
fn checked_literal_format_interpreter_and_native_preserve_staged_scalar() {
    let program = parse(SOURCE, Path::new("literal-format-execution.spx")).unwrap();
    let fixture = Fixture::new(SOURCE);
    let interpreted = interpreter::interpret(
        &fixture.source,
        "format.success",
        &[],
        &InterpreterOptions::default(),
    )
    .unwrap();
    assert!(
        interpreted.envelope.contains("\"value\":\"7\""),
        "{}",
        interpreted.envelope
    );
    assert!(
        Command::new("clang").arg("--version").output().is_ok(),
        "checked literal format native gate requires clang"
    );
    let executable = fixture
        .root
        .join(format!("format-native{}", std::env::consts::EXE_SUFFIX));
    codegen::build(&program, &executable).unwrap();
    let output = Command::new(&executable).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");
    std::fs::remove_file(executable).unwrap();
    fixture.cleanup();
}

#[test]
fn checked_literal_format_wasm_repeats_success_and_after_commit_failure() {
    assert!(
        Command::new("node").arg("--version").output().is_ok(),
        "checked literal format standalone Wasm gate requires Node.js"
    );
    let source = format!(
        r#"{SOURCE}
@id("format.reuse")
fn reuse() -> i64 {{ string_len(string_format("{{}}", 1)) }}
"#
    );
    let program = parse(&source, Path::new("literal-format-wasm.spx")).unwrap();
    let artifact = emit_module(
        &program,
        &[
            "format.success".into(),
            "format.failure".into(),
            "format.reuse".into(),
        ],
        InternalStringOptions {
            max_cumulative_bytes: Some(2),
            ..InternalStringOptions::default()
        },
    )
    .unwrap();
    assert!(artifact
        .descriptor()
        .contains("\"profile\":\"literal-format-v1\""));
    assert!(artifact
        .runtime_source()
        .contains("(status===11||status===34)!==(cause!==null)"));
    assert!(artifact
        .runtime_source()
        .contains("status===34)result=Object.freeze({kind:\"failure\",domain:\"semaprax.string-format.v1\",code:1})"));
    let mut fixture = Fixture::new(&source);
    fixture.write("program.wasm", artifact.wasm_bytes());
    fixture.write("program.mjs", artifact.runtime_source());
    let script = fixture.write("probe.mjs", r#"import {readFileSync} from 'node:fs';
import {instantiate} from './program.mjs';
const api = await instantiate(Uint8Array.from(readFileSync('program.wasm')));
for (let i=0;i<8;i++) {
  const result=api.call('format.failure');
  if(result.kind!=='failure'||result.domain!=='semaprax.string-format.v1'||result.code!==1) throw Error(JSON.stringify(result));
  const reused=api.call('format.reuse');
  if(reused.kind!=='success'||reused.value!==1n) throw Error('literal formatter did not recover on the same instance');
}
"#);
    let output = Command::new("node")
        .current_dir(&fixture.root)
        .arg(script)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fixture.cleanup();
}

#[test]
fn checked_literal_format_native_join_failure_is_sticky_after_commit() {
    assert!(
        Command::new("clang").arg("--version").output().is_ok(),
        "checked literal format native failure gate requires clang"
    );
    let source = r#"module test.format_native_failure;
@id("app.main") fn main() -> i64 {
    let rendered = string_format("{}", string_from_i64(1));
    string_len(rendered)
}"#;
    let program = parse(source, Path::new("format-native-failure.spx")).unwrap();
    let emitted = codegen::emit_c(&program).unwrap();
    let marker = "#define SPX_FORMAT_STATUS_DOMAIN_V1";
    let (before, after) = emitted.split_once(marker).expect("format worker runtime");
    let old = "struct spx_string_v10 *value = (struct spx_string_v10 *)malloc(";
    assert!(after.contains(old));
    let after = after.replacen(
        old,
        "struct spx_string_v10 *value = (struct spx_string_v10 *)spx_test_malloc(",
        1,
    );
    let injected = format!("{before}static unsigned spx_test_malloc_count;\nstatic void *spx_test_malloc(size_t bytes) {{ if (++spx_test_malloc_count == 1) return NULL; return malloc(bytes); }}\n{marker}{after}");
    let mut fixture = Fixture::new(source);
    let c = fixture.write("format-failure.c", injected);
    let binary = fixture
        .root
        .join(format!("format-failure{}", std::env::consts::EXE_SUFFIX));
    let compile = Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror"])
        .arg(c)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let output = Command::new(&binary).output().unwrap();
    assert_eq!(output.status.code(), Some(73), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("semaprax.string-format.v1/1"),
        "{output:?}"
    );
    std::fs::remove_file(binary).unwrap();
    fixture.cleanup();
}

#[test]
fn checked_literal_format_aggregate_wasm_host_failure_reenters() {
    assert!(
        Command::new("node").arg("--version").output().is_ok(),
        "checked literal format aggregate Wasm gate requires Node.js"
    );
    let source = r#"module test.format_wasm_failure;
@id("app.main") fn main() -> i64 {
    let rendered = string_format("{}{}", 1, 2);
    string_len(rendered)
}"#;
    let scalar = parse(source, Path::new("format-wasm-scalar.spx")).unwrap();
    let scalar_dir = crate::temp_dir::TempDir::new("format-scalar");
    wasm::build_web(&scalar, &scalar_dir.join("web")).unwrap();
    let aggregate_source = source.replacen(
        "@id(\"app.main\") fn main() -> i64 {",
        "@id(\"format.private\") record Private { @id(\"format.private.marker\") marker: i64, }\n@id(\"app.main\") fn main() -> i64 {",
        1,
    ).replace(
        "    let rendered = string_format(\"{}{}\", 1, 2);\n    string_len(rendered)",
        "    let private = Private { marker: 1 };\n    let rendered = string_format(\"{}{}\", 1, 2);\n    if private.marker == 1 { string_len(rendered) } else { 0 }",
    );
    let program = parse(&aggregate_source, Path::new("format-wasm-failure.spx")).unwrap();
    let fixture = Fixture::new(&aggregate_source);
    let web = fixture.root.join("web");
    wasm::build_web(&program, &web).unwrap();
    std::fs::write(web.join("probe.mjs"), r#"import {readFile} from 'node:fs/promises';
import {instantiateBytes,semanticStatus} from './semaprax.js';
const bytes=await readFile('./app.wasm');
const limited=await instantiateBytes(bytes,{maxOwnedByteEntries:1});
for(let index=0;index<8;index++) {
  let status=null;
  try { limited.instance.exports.semaprax_main(); } catch(error) { status=semanticStatus(error); }
  if(status?.domain_id!=='semaprax.string-format.v1'||status.code!==1) throw Error(JSON.stringify(status));
}
const ordinary=await instantiateBytes(bytes,{maxOwnedByteEntries:8});
if(ordinary.instance.exports.semaprax_main()!==2n) throw Error('format success result');
"#).unwrap();
    let output = Command::new("node")
        .arg("probe.mjs")
        .current_dir(&web)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_dir_all(web).unwrap();
    let aggregate_success_source = SOURCE.replacen(
        "@id(\"format.success\")",
        "@id(\"format.private\") record Private { @id(\"format.private.marker\") marker: i64, }\n\n@id(\"format.success\")",
        1,
    ).replace(
        "fn main() -> i64 { success() }",
        "fn main() -> i64 { let private = Private { marker: 7 }; if private.marker == 7 { success() } else { 0 } }",
    );
    let success_program = parse(
        &aggregate_success_source,
        Path::new("format-wasm-success.spx"),
    )
    .unwrap();
    let success_web = fixture.root.join("success-web");
    wasm::build_web(&success_program, &success_web).unwrap();
    std::fs::write(
        success_web.join("probe.mjs"),
        r#"import {readFile} from 'node:fs/promises';
import {instantiateBytes} from './semaprax.js';
const {instance}=await instantiateBytes(await readFile('./app.wasm'));
if(instance.exports.semaprax_main()!==7n) throw Error('aggregate staged-scalar success');
"#,
    )
    .unwrap();
    let success_output = Command::new("node")
        .arg("probe.mjs")
        .current_dir(&success_web)
        .output()
        .unwrap();
    assert!(
        success_output.status.success(),
        "{}",
        String::from_utf8_lossy(&success_output.stderr)
    );
    std::fs::remove_dir_all(success_web).unwrap();
    fixture.cleanup();
}

#[test]
fn checked_literal_format_standalone_counts_private_owners_and_admits_integer_widths() {
    // No owned argument or binding inflates the canonical owner inventory:
    // the worker itself must account for the three simultaneously live handles.
    let source = r#"module test.format_private_owners;
@id("app.main") fn main()->i64 { string_len(string_format("{}{}{}{}", 1, 2u8, 3usize, false)) }
"#;
    let program = parse(source, Path::new("format-private-owners.spx")).unwrap();
    let mut fixture = Fixture::new(source);
    for (name, owners) in [("default", None), ("limited", Some(2))] {
        let artifact = emit_module(
            &program,
            &["app.main".into()],
            InternalStringOptions {
                max_live_owners: owners,
                ..InternalStringOptions::default()
            },
        )
        .unwrap();
        wasmparser::Validator::new()
            .validate_all(artifact.wasm_bytes())
            .unwrap();
        let descriptor: serde_json::Value = serde_json::from_str(artifact.descriptor()).unwrap();
        assert!(descriptor["derived_owner_capacity"].as_u64().unwrap() >= 3);
        fixture.write(&format!("{name}.wasm"), artifact.wasm_bytes());
        fixture.write(&format!("{name}.mjs"), artifact.runtime_source());
    }
    let script = fixture.write("probe.mjs", r#"import {readFileSync} from 'node:fs';
import {instantiate as ordinary} from './default.mjs';
import {instantiate as limited} from './limited.mjs';
const ok = await ordinary(Uint8Array.from(readFileSync('default.wasm')));
const small = await limited(Uint8Array.from(readFileSync('limited.wasm')));
for(let i=0;i<8;i++) {
 const result=ok.call('app.main');
 if(result.kind!=='success'||result.value!==8n) throw Error(String(result.value));
 const refused=small.call('app.main');
 if(refused.kind!=='failure'||refused.domain!=='semaprax.string-format.v1'||refused.code!==1) throw Error(JSON.stringify(refused));
}
"#);
    let output = Command::new("node")
        .current_dir(&fixture.root)
        .arg(script)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fixture.cleanup();
}

#[test]
fn checked_literal_format_same_c_o0_o2_preserves_success_precommit_failure_and_render_settlement() {
    use crate::native_names::declaration as symbol;
    let source = format!(
        r#"{SOURCE}
@id("format.reject")
fn reject(text: string) -> string requires string_len(text) < 0 {{ text }}
@id("format.precommit")
fn precommit() -> i64 {{
    let prefix = "staged";
    let rendered = string_format("{{}}{{}}", prefix, reject("late"));
    string_len(rendered)
}}
"#
    );
    let program = semaprax::check(&source, "format-paired-native.spx").unwrap();
    let resolved = hir::resolve(&program).unwrap();
    // Public HIR validation includes complete cleanup-plan replay.
    hir::validate(&resolved).unwrap();
    let emitted = codegen::emit_c(&program).unwrap();
    assert_eq!(emitted, codegen::emit_c(&program).unwrap());
    let marker = "#define SPX_FORMAT_STATUS_DOMAIN_V1";
    let (before, after) = emitted
        .split_once(marker)
        .expect("same checked format worker");
    let allocation = "struct spx_string_v10 *value = (struct spx_string_v10 *)malloc(";
    assert!(after.contains(allocation));
    // Exactly the original helper-failure injection boundary, now observed
    // through both optimized C11 executions and the complete allocator inventory.
    let worker = after.replacen(
        allocation,
        "struct spx_string_v10 *value = (struct spx_string_v10 *)format_pair_malloc(",
        1,
    );
    let tracked = format!("{before}{marker}{worker}").replace("realloc(", "format_pair_realloc(");
    let mut probe = String::from(include_str!("../support/native_fixture_stdio.c"));
    probe.push_str(include_str!(
        "../native_owned_utf8_settlement_v1/allocations.c"
    ));
    probe.push_str(
        r#"
static unsigned format_pair_requests, format_pair_refuse_at, format_pair_realloc_requests;
static void *format_pair_malloc(size_t bytes) {
    if (++format_pair_requests == format_pair_refuse_at) return NULL;
    return malloc(bytes);
}
static __attribute__((unused)) void *format_pair_realloc(void *pointer, size_t bytes) {
    ++format_pair_realloc_requests;
    return realloc(pointer, bytes);
}
"#,
    );
    probe.push_str(&tracked);
    probe.push_str("\n#undef malloc\n#undef free\n");
    probe.push_str(&format!(
        "#define PAIR_SUCCESS {}\n#define PAIR_PRECOMMIT {}\n#define PAIR_POSTCOMMIT {}\n",
        symbol("format.success"),
        symbol("format.precommit"),
        symbol("format.failure")
    ));
    probe.push_str(r#"
int main(void) {
    REQUIRE(fixture_binary_stdout());
    struct spx_status_entry entries[32];
    struct spx_context context = {0};
    REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));
    for (unsigned repeat=0; repeat<3; ++repeat) {
        for (unsigned scenario=0; scenario<3; ++scenario) {
            size_t allocated=fixture_allocations, freed=fixture_frees;
            int64_t result=INT64_MIN;
            format_pair_requests=0;
            format_pair_realloc_requests=0;
            format_pair_refuse_at=scenario==0 ? 0 : 1;
            spx_status_token token=scenario==0 ? PAIR_SUCCESS(&context,&result)
                : scenario==1 ? PAIR_PRECOMMIT(&context,&result)
                : PAIR_POSTCOMMIT(&context,&result);
            if (scenario==0) {
                REQUIRE(token==0 && result==7 && format_pair_requests>0);
            } else {
                REQUIRE(token!=0 && result==INT64_MIN);
                const struct spx_normalized_status *status=spx_status_resolve(&context,token);
                REQUIRE(status!=NULL && status->code==1);
                REQUIRE(strcmp(status->domain_id,scenario==1 ? "semaprax.contract.v1" : "semaprax.string-format.v1")==0);
                REQUIRE(format_pair_requests==(scenario==1 ? 0u : 1u));
            }
            REQUIRE(format_pair_realloc_requests==0);
            REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);
            REQUIRE(fixture_allocations>allocated && fixture_frees>freed);
            printf("%u:%u:%zu:%zu:%u:%zu\n",repeat,scenario,
                fixture_allocations-allocated,fixture_frees-freed,
                format_pair_requests,fixture_peak);
        }
    }
    return 0;
}
"#);
    let mut fixture = Fixture::new(&source);
    let o0 = fixture.native(&probe, "-O0");
    let o2 = fixture.native(&probe, "-O2");
    assert_eq!(o0.lines().count(), 9);
    assert_eq!(
        o0, o2,
        "same checked source/C probe must preserve every observed allocation/settlement tuple"
    );
    fixture.cleanup();
}

#[test]
fn checked_literal_format_native_character_snapshots_and_refusals() {
    use crate::native_names::declaration as symbol;
    // The control forces each constructor to produce an independently owned
    // value. Both paths move all named Strings at the same grouped commit.
    let source = r#"module test.format_chars;
@id("chars.direct") fn direct() -> string {
    let mut c = 'é';
    string_format("{}{}{}{}", string_from_char(c), string_from_char({ c = '\u{0}'; c }),
        string_from_char('€'), string_from_char('\u{1F600}'))
}
@id("chars.owned") fn owned() -> string {
    let mut c = 'é';
    let a = string_from_char(c);
    let b = string_from_char({ c = '\u{0}'; c });
    let d = string_from_char('€');
    let e = string_from_char('\u{1F600}');
    string_format("{}{}{}{}", a, b, d, e)
}
@id("chars.reject") fn reject(x: i64) -> i64 requires x < 0 { x }
@id("chars.late") fn late() -> string {
    let owner = "prefix";
    string_format("{}{}{}", owner, string_from_char('a'), reject(1))
}
@id("app.main") fn main() -> i64 { string_len(direct()) }
"#;
    let program = semaprax::check(source, "format-chars.spx").unwrap();
    let canonical = format::canonical(&program);
    let again = semaprax::check(&canonical, "format-chars.spx").unwrap();
    assert_eq!(format::canonical(&again), canonical);
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains("\"kind\":\"literal_format\""));
    graph::verify_json(&program, &graph).unwrap();
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
    let emitted = codegen::emit_c(&program).unwrap();
    assert_eq!(emitted.matches(" = spx_string_from_char(").count(), 4);
    assert_eq!(emitted.matches(" = spx_append_scalar_v1(").count(), 5);
    assert_eq!(emitted.matches("uint64_t spx_append_scalar_v1(").count(), 1);
    assert!(!emitted.contains("spx_string_append_char("));
    // Combining the two consumers must not define the scalar encoder twice.
    let both = format!(
        r#"{source}
@id("chars.append") fn append_char() -> string {{
    let mut text = "";
    text = string_concat(text, string_from_char('a'));
    text
}}
"#
    );
    let both = codegen::emit_c(&semaprax::check(&both, "both.spx").unwrap()).unwrap();
    assert!(both.contains(" = spx_string_append_char("));
    assert_eq!(both.matches("uint64_t spx_append_scalar_v1(").count(), 1);
    let mut probe = String::from(include_str!("../support/native_fixture_stdio.c"));
    probe.push_str(include_str!(
        "../native_owned_utf8_settlement_v1/allocations.c"
    ));
    probe.push_str(
        r#"
#undef malloc
static size_t requests, refuse;
static void *char_probe_malloc(size_t size) {
    if (++requests == refuse) return NULL;
    return fixture_malloc(size);
}
#define malloc char_probe_malloc
"#,
    );
    probe.push_str(&emitted);
    probe.push_str("\n#undef malloc\n#undef free\n");
    probe.push_str(&format!(
        "#define DIRECT {}\n#define OWNED {}\n#define LATE {}\n",
        symbol("chars.direct"),
        symbol("chars.owned"),
        symbol("chars.late")
    ));
    probe.push_str(
        r#"
int main(void) {
    REQUIRE(fixture_binary_stdout());
    const unsigned char expected[] = {0xc3,0xa9,0,0xe2,0x82,0xac,0xf0,0x9f,0x98,0x80};
    struct spx_status_entry entries[32];
    struct spx_context context = {0};
    REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));
    for (unsigned scenario = 0; scenario < 6; ++scenario) {
        size_t before = fixture_allocations;
        requests = 0;
        /* Success on both paths, output refusals, late contract failure
           before the second request, then ordinary constructor refusal. */
        const size_t reject_at[] = {0,0,1,5,2,1};
        const size_t counts[] = {1,5,1,5,1,1};
        refuse = reject_at[scenario];
        char sentinel, *text = &sentinel;
        spx_status_token token = scenario == 4 ? LATE(&context, &text)
            : scenario == 0 || scenario == 2 ? DIRECT(&context, &text)
            : OWNED(&context, &text);
        REQUIRE(requests == counts[scenario]);
        if (scenario < 2) {
            REQUIRE(token == 0 && text != &sentinel);
            REQUIRE(spx_string_length_v10(text) == sizeof expected);
            REQUIRE(memcmp(text, expected, sizeof expected) == 0);
            spx_string_drop(text);
        } else {
            REQUIRE(token != 0 && text == &sentinel);
            const struct spx_normalized_status *status = spx_status_resolve(&context,token);
            REQUIRE(status != NULL && status->code == 1);
            const char *domain = scenario == 4 ? "semaprax.contract.v1"
                : scenario == 5 ? "semaprax.allocation.v1" : "semaprax.string-format.v1";
            REQUIRE(strcmp(status->domain_id,domain) == 0);
        }
        REQUIRE(fixture_live == 0 && fixture_allocations == fixture_frees);
        printf("%u:%zu:%zu\n",scenario,requests,fixture_allocations-before);
    }
    return 0;
}
"#,
    );
    let mut fixture = Fixture::new(source);
    for mode in ["-O0", "-O2"] {
        let observed = fixture.native(&probe, mode);
        assert_eq!(observed, "0:1:1\n1:5:5\n2:1:0\n3:5:4\n4:1:1\n5:1:0\n");
        eprintln!("OPT3338 {mode} scenario:requests:allocations\n{observed}");
    }
    fixture.cleanup();
}
