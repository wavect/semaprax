//! Explicit transfer plus unchanged clone semantics on actual owned engines.
use super::owned_string_loops_v1::support::Fixture;
use crate::native_names::declaration as symbol;
use semaprax::interpreter::InterpreterOptions;
use semaprax::{codegen, hir, interpreter, wasm};
use std::process::Command;

const SOURCE: &str = r#"module transfer.runtime;
@id("take") fn take(text:string)->string {string_take(text)}
@id("copy") fn copy(text:string)->string {text}
@id("sink") fn sink(text:string,n:i64)->i64 {string_len(text)+n}
@id("reject") fn reject(text:string)->i64 requires string_len(text)<0 {string_len(text)}
@id("badpost") fn badpost(text:string)->string ensures string_len(result)<0 {string_take(text)}
@id("unicode") fn unicode()->i64 {string_len(take("é\u{0}"))}
@id("empty") fn empty()->i64 {string_len(take(""))}
@id("clone") fn clone()->i64 {string_len(copy("é\u{0}"))}
@id("late") fn late()->i64 {let text="é\u{0}";sink(string_take(text),1/0)}
@id("pre") fn pre()->i64 {let text="é\u{0}";reject(string_take(text))}
@id("post") fn post()->i64 {let text="é\u{0}";string_len(badpost(string_take(text)))}
@id("main") fn main()->i64 {unicode()}
"#;

#[test]
fn explicit_transfer_preserves_native_carriers_clone_baseline_and_failure_settlement() {
    // A final owning read can hand over the original. Keep an independent
    // two-allocation control whose first owner is read again after the copy.
    let native_source = format!(
        r#"{SOURCE}
@id("keep") fn keep() -> i64 {{
    let a = "é\u{{0}}";
    let b = a;
    string_len(a) + string_len(b)
}}
"#
    );
    let ast = semaprax::check(&native_source, "string-transfer-runtime.spx").unwrap();
    let program = hir::resolve(&ast).unwrap();
    hir::validate(&program).unwrap();
    let generated = codegen::emit_c(&ast).unwrap();
    assert_eq!(generated, codegen::emit_c(&ast).unwrap());
    // The allocation observer encloses original String construction through final
    // settlement. Fixed context/observer metadata are initialized before each call.
    // Existing realloc requests are counted too, without changing settlement hooks.
    let tracked = generated.replace("realloc(", "transfer_realloc(");
    let mut probe=format!("{}\n{}\nstatic unsigned transfer_realloc_requests;\nstatic __attribute__((unused)) void *transfer_realloc(void *p,size_t n){{++transfer_realloc_requests;return realloc(p,n);}}\n{tracked}\n#undef malloc\n#undef free\nint main(void){{REQUIRE(fixture_binary_stdout());struct spx_status_entry entries[32];struct spx_context context={{0}};REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));\n",
 include_str!("../support/native_fixture_stdio.c"),include_str!("../native_owned_utf8_settlement_v1/allocations.c"));
    for (id, value, allocations) in [
        ("unicode", 3, 1),
        ("empty", 0, 1),
        ("clone", 3, 1),
        ("keep", 6, 2),
    ] {
        probe.push_str(&format!("for(unsigned i=0;i<3;++i){{uint64_t before=fixture_allocations;unsigned requests=transfer_realloc_requests;int64_t result=INT64_MIN;REQUIRE({}(&context,&result)==0);REQUIRE(result=={value});REQUIRE(fixture_allocations-before=={allocations});REQUIRE(transfer_realloc_requests==requests);REQUIRE(fixture_live==0&&fixture_allocations==fixture_frees);}}\n",symbol(id)));
    }
    for (id, domain, code) in [
        ("late", "semaprax.arithmetic.v1", 4),
        ("pre", "semaprax.contract.v1", 1),
        ("post", "semaprax.contract.v1", 2),
    ] {
        probe.push_str(&format!("for(unsigned i=0;i<3;++i){{int64_t result=INT64_MIN;spx_status_token token={}(&context,&result);REQUIRE(token!=0);const struct spx_normalized_status *status=spx_status_resolve(&context,token);REQUIRE(status!=NULL);REQUIRE(strcmp(status->domain_id,\"{domain}\")==0&&status->code=={code});REQUIRE(result==INT64_MIN);REQUIRE(fixture_live==0&&fixture_allocations==fixture_frees);}}\n",symbol(id)));
    }
    probe.push_str("return 0;}\n");
    let mut fixture = Fixture::new(&native_source);
    for level in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, level), "");
    }
    fixture.cleanup();
}

#[test]
fn explicit_transfer_interpreter_and_private_wasm_reentry_keep_selected_status() {
    let ast = semaprax::check(SOURCE, "string-transfer-runtime.spx").unwrap();
    let mut fixture = Fixture::new(SOURCE);
    for _ in 0..3 {
        for (id, value) in [("unicode", 3), ("empty", 0), ("clone", 3)] {
            let report = interpreter::internal_strings::interpret(
                &fixture.source,
                id,
                &[],
                &InterpreterOptions::default(),
            )
            .unwrap();
            assert!(report.returned);
            assert!(
                report.envelope.contains(&format!("\"value\":\"{value}\"")),
                "{}",
                report.envelope
            );
            interpreter::internal_strings::verify_envelope_against_source(
                &report.envelope,
                &fixture.source,
            )
            .unwrap();
        }
        for (id, domain, code) in [
            ("late", "semaprax.arithmetic.v1", 4),
            ("pre", "semaprax.contract.v1", 1),
            ("post", "semaprax.contract.v1", 2),
        ] {
            let report = interpreter::internal_strings::interpret(
                &fixture.source,
                id,
                &[],
                &InterpreterOptions::default(),
            )
            .unwrap();
            assert!(!report.returned);
            let envelope: serde_json::Value = serde_json::from_str(&report.envelope).unwrap();
            let outcome = &envelope["payload"]["outcome"];
            assert_eq!(outcome["kind"], "failed");
            assert_eq!(outcome["status"]["domain_id"], domain);
            assert_eq!(outcome["status"]["code"], code);
            assert!(outcome.get("value").is_none());
            interpreter::internal_strings::verify_envelope_against_source(
                &report.envelope,
                &fixture.source,
            )
            .unwrap();
        }
    }
    let exports = ["unicode", "empty", "clone", "late", "pre", "post"].map(str::to_owned);
    let artifact = wasm::internal_strings::emit_module(
        &ast,
        &exports,
        wasm::internal_strings::InternalStringOptions::default(),
    )
    .unwrap();
    fixture.write("program.wasm", artifact.wasm_bytes());
    // Test-only counters surround the actual compiler-paired host mint/copy/drop
    // operations. They expose no handle, import replacement or mint authority.
    // Existing authenticate/delete/settle checks remain byte-for-byte present.
    let mut runtime = artifact.runtime_source().to_owned();
    for (before, after) in [
        (
            "const bytes=new Bytes(length);fill(bytes);",
            "const bytes=new Bytes(length);++takeMints;takeMintBytes+=length;fill(bytes);",
        ),
        (
            "out=>apply(byteSet,out,[source,0])",
            "out=>{++takeCopies;takeCopyBytes+=source.length;apply(byteSet,out,[source,0])}",
        ),
        (
            "out=>apply(byteSet,out,[bytes,0])",
            "out=>{++takeCopies;takeCopyBytes+=bytes.length;apply(byteSet,out,[bytes,0])}",
        ),
        (
            "liveBytes-=bytes.length;",
            "liveBytes-=bytes.length;++takeDrops;takeDropBytes+=bytes.length;",
        ),
    ] {
        assert_eq!(
            runtime.matches(before).count(),
            1,
            "exact host observation boundary {before}"
        );
        runtime = runtime.replacen(before, after, 1);
    }
    runtime.push_str("\nlet takeMints=0,takeMintBytes=0,takeCopies=0,takeCopyBytes=0,takeDrops=0,takeDropBytes=0;\nexport function takeObservation(){return Object.freeze([takeMints,takeMintBytes,takeCopies,takeCopyBytes,takeDrops,takeDropBytes])}\n");
    fixture.write("program.mjs", runtime);
    let script=fixture.write("probe.mjs",r#"import {readFileSync} from 'node:fs';
import {instantiate,takeObservation} from './program.mjs';
const api=await instantiate(Uint8Array.from(readFileSync('program.wasm')));
function observe(id,mints,bytes,body){
 const before=takeObservation();body();const after=takeObservation();
 const expected=[mints,bytes,mints,bytes,mints,bytes];
 for(let j=0;j<expected.length;j++)if(after[j]-before[j]!==expected[j])throw Error(id+' owner/copy census '+j+': '+(after[j]-before[j]));
 if(after[0]!==after[4]||after[1]!==after[5])throw Error(id+' retained owner');
}
for(let i=0;i<3;i++){
 for(const [id,value,mints,bytes] of [['unicode',3n,1,3],['empty',0n,1,0],['clone',3n,2,6]])observe(id,mints,bytes,()=>{const r=api.call(id);if(r.kind!=='success'||r.value!==value)throw Error(JSON.stringify(r));});
 // late fails while staging the second argument: only the literal owner exists. A
 // contract condition is not a while-condition read, so `string_len(text)` in
 // `reject` requires and `string_len(result)` in `badpost` ensures each take one
 // ordinary owning-read clone (mint+copy+drop of 3 bytes) beside the literal.
 for(const [id,domain,code,mints,bytes] of [['late','semaprax.arithmetic.v1',4,1,3],['pre','semaprax.contract.v1',1,2,6],['post','semaprax.contract.v1',2,2,6]])observe(id,mints,bytes,()=>{const r=api.call(id);if(r.kind!=='failure'||r.domain!==domain||r.code!==code||'value'in r)throw Error(JSON.stringify(r));});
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

const RECORD_SOURCE: &str = r#"module transfer.record;
@id("task") record Task {@id("task.title") title:string,@id("task.label") label:string,@id("task.points") points:i64,}
@id("extract") fn extract(item:own Task)->string {
 match own item {Task {title:text,label:tag,points:points}=>string_take(text),}
}
@id("old") fn old(item:own Task)->string {
 match own item {Task {title:text,label:tag,points:points}=>text,}
}
@id("record.take") fn transferred()->i64 {string_len(extract(Task {title:"é\u{0}",label:"x",points:7}))}
@id("record.old") fn cloned()->i64 {string_len(old(Task {title:"é\u{0}",label:"x",points:7}))}
@id("main") fn main()->i64 {transferred()+cloned()}
"#;

#[test]
fn named_destructured_string_leaf_keeps_clone_reference_and_all_engine_settlement() {
    let ast = semaprax::check(RECORD_SOURCE, "string-transfer-record.spx").unwrap();
    let canonical = semaprax::format::canonical(&ast);
    let reparsed = semaprax::check(&canonical, "string-transfer-record.spx").unwrap();
    assert_eq!(canonical, semaprax::format::canonical(&reparsed));
    let graph = semaprax::graph::to_json(&ast).unwrap();
    semaprax::graph::verify_json(&ast, &graph).unwrap();
    let program = hir::resolve(&ast).unwrap();
    hir::validate(&program).unwrap();
    let generated = codegen::emit_c(&ast).unwrap();
    let tracked = generated.replace("realloc(", "transfer_realloc(");
    let mut probe = format!("{}\n{}\nstatic unsigned transfer_realloc_requests;\nstatic __attribute__((unused)) void *transfer_realloc(void *p,size_t n){{++transfer_realloc_requests;return realloc(p,n);}}\n{tracked}\n#undef malloc\n#undef free\nint main(void){{REQUIRE(fixture_binary_stdout());struct spx_status_entry entries[32];struct spx_context context={{0}};REQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,NULL));\n",
        include_str!("../support/native_fixture_stdio.c"), include_str!("../native_owned_utf8_settlement_v1/allocations.c"));
    // Two original literal owners. The saved owning-read reference adds exactly
    // one physical title clone; take forwards that same leaf without replacing it.
    for (id, allocations) in [("record.take", 2), ("record.old", 3)] {
        probe.push_str(&format!("for(unsigned i=0;i<3;++i){{size_t before=fixture_allocations;unsigned requests=transfer_realloc_requests;int64_t result=INT64_MIN;REQUIRE({}(&context,&result)==0);REQUIRE(result==3);REQUIRE(fixture_allocations-before=={allocations});REQUIRE(transfer_realloc_requests==requests);REQUIRE(fixture_live==0&&fixture_allocations==fixture_frees);}}\n", symbol(id)));
    }
    probe.push_str("return 0;}\n");
    let mut fixture = Fixture::new(&canonical);
    for level in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, level), "");
    }
    for _ in 0..3 {
        for id in ["record.take", "record.old"] {
            let report = interpreter::internal_strings::interpret(
                &fixture.source,
                id,
                &[],
                &InterpreterOptions::default(),
            )
            .unwrap();
            assert!(report.returned);
            let envelope: serde_json::Value = serde_json::from_str(&report.envelope).unwrap();
            assert_eq!(envelope["payload"]["outcome"]["value"], "3");
            interpreter::internal_strings::verify_envelope_against_source(
                &report.envelope,
                &fixture.source,
            )
            .unwrap();
        }
    }
    let web = fixture.root.join("web");
    wasm::build_web(&ast, &web).unwrap();
    std::fs::write(web.join("probe.mjs"), r#"import {readFile} from 'node:fs/promises';
import {instantiateBytes} from './semaprax.js';
const {instance}=await instantiateBytes(await readFile('./app.wasm'),{maxOwnedByteEntries:16});
for(let i=0;i<3;i++) if(instance.exports.semaprax_main()!==6n) throw Error('named String leaf transfer or clone settlement changed');
"#).unwrap();
    let output = Command::new("node")
        .current_dir(&web)
        .arg(web.join("probe.mjs"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let names = [
        "app.wasm",
        "semaprax.js",
        "index.html",
        "package.json",
        "semaprax.manifest.json",
        "probe.mjs",
    ];
    assert_eq!(std::fs::read_dir(&web).unwrap().count(), names.len());
    for name in names {
        std::fs::remove_file(web.join(name)).unwrap();
    }
    std::fs::remove_dir(web).unwrap();
    fixture.cleanup();
}

#[test]
fn explicit_transfer_fuel_sweep_never_refuels_or_publishes_a_partial_owner() {
    let fixture = Fixture::new(SOURCE);
    for entry in ["unicode", "empty", "clone", "late", "pre", "post"] {
        let ordinary = interpreter::internal_strings::interpret(
            &fixture.source,
            entry,
            &[],
            &InterpreterOptions::default(),
        )
        .unwrap();
        let baseline: serde_json::Value = serde_json::from_str(&ordinary.envelope).unwrap();
        let steps = baseline["payload"]["fuel"]["steps_used"].as_u64().unwrap() as usize;
        assert!(steps > 1);
        for limit in 1..steps {
            let options =
                InterpreterOptions::new(InterpreterOptions::default().max_bytes, limit).unwrap();
            let refused =
                interpreter::internal_strings::interpret(&fixture.source, entry, &[], &options)
                    .unwrap();
            assert!(!refused.returned, "{entry} fuel {limit}");
            interpreter::internal_strings::verify_envelope_against_source(
                &refused.envelope,
                &fixture.source,
            )
            .unwrap();
            let receipt: serde_json::Value = serde_json::from_str(&refused.envelope).unwrap();
            assert_eq!(receipt["payload"]["outcome"]["kind"], "fuel_exhausted");
            assert!(receipt["payload"]["outcome"].get("value").is_none());
            assert_eq!(receipt["payload"]["fuel"]["budget"], limit);
            assert_eq!(receipt["payload"]["fuel"]["steps_used"], limit);
            assert_eq!(receipt["payload"]["fuel"]["exhausted"], true);
        }
        let exact = interpreter::internal_strings::interpret(
            &fixture.source,
            entry,
            &[],
            &InterpreterOptions::new(InterpreterOptions::default().max_bytes, steps).unwrap(),
        )
        .unwrap();
        let receipt: serde_json::Value = serde_json::from_str(&exact.envelope).unwrap();
        assert_eq!(
            receipt["payload"]["outcome"],
            baseline["payload"]["outcome"]
        );
        assert_eq!(receipt["payload"]["fuel"]["exhausted"], false);
    }
    fixture.cleanup();
}
