//! Provisional Vec result length is readable only in the postcondition.
use semaprax::{codegen, format, graph, hir, interpreter, wasm};
use std::process::Command;

fn fixture(populated: bool, fail: bool) -> String {
    let body = if populated {
        "let empty = vec_with_capacity<i64>(1usize); vec_push<i64>(empty, 7)"
    } else {
        "vec_with_capacity<i64>(1usize)"
    };
    let expected = usize::from(populated) + usize::from(fail);
    format!(
        r#"module test.vec_result;
@id("test.make") fn make() -> Vec<i64>
    ensures vec_len<i64>(result) == {expected}usize
{{ {body} }}
@id("app.main") fn main() -> i64 {{
    let value = make();
    i64_from_usize(vec_len<i64>(value))
}}
"#
    )
}

#[test]
fn vec_result_length_projection_and_closed_controls() {
    for populated in [false, true] {
        let source = fixture(populated, false);
        let program = semaprax::check(&source, "vec-result.spx").unwrap();
        let canonical = format::canonical(&program);
        let roundtrip = semaprax::check(&canonical, "vec-result.spx").unwrap();
        assert_eq!(format::canonical(&roundtrip), canonical);
        let before = graph::to_json(&program).unwrap();
        let after = graph::to_json(&roundtrip).unwrap();
        assert_eq!(before, after);
        let value: serde_json::Value = serde_json::from_str(&before).unwrap();
        let make = value["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == "test.make")
            .unwrap();
        let post = &make["ensures_graph"][0];
        assert_eq!(post["left"]["callee"], "core.vec.len");
        assert_eq!(post["left"]["args"][0]["place"]["root"], make["result_id"]);
        hir::validate(&hir::resolve(&program).unwrap()).unwrap();
    }
    let good = fixture(false, false);
    let noncopy = r#"module test.bad_owned_result;
@id("test.bad") fn bad() -> Vec<string>
    ensures vec_len<string>(result) == 0usize
{ vec_with_capacity<string>(1usize) }
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(semaprax::check(noncopy, "bad-owned-result.spx").is_err());
    let capacity = good.replace("vec_len<i64>(result)", "vec_capacity<i64>(result)");
    let errors = semaprax::check(&capacity, "bad-capacity.spx").unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-O118"), "{errors:?}");
    for bad in [
        good.replace("vec_len<i64>(result)", "vec_capacity<i64>(result)"),
        good.replace("vec_len<i64>(result)", "vec_get<i64>(result, 0usize)"),
        good.replace(
            "ensures vec_len<i64>(result) == 0usize",
            "requires vec_len<i64>(result) == 0usize",
        ),
        good.replace(
            "vec_len<i64>(result)",
            "vec_len<i64>(vec_with_capacity<i64>(1usize))",
        ),
    ] {
        assert!(
            semaprax::check(&bad, "bad-vec-result.spx").is_err(),
            "{bad}"
        );
    }
}

#[test]
fn vec_result_length_interpreter_native_and_wasm() {
    let root = crate::temp_dir::TempDir::new("vec-result-length");
    for (populated, fail) in [(false, false), (true, false), (true, true)] {
        let source = fixture(populated, fail);
        let program = semaprax::check(&source, "vec-result.spx").unwrap();
        let path = root.join("program.spx");
        std::fs::write(&path, &source).unwrap();
        let interpreted = interpreter::interpret(
            &path,
            "app.main",
            &[],
            &interpreter::InterpreterOptions::default(),
        )
        .unwrap();
        assert_eq!(interpreted.returned, !fail, "{}", interpreted.envelope);
        if !fail {
            assert!(interpreted
                .envelope
                .contains(&format!("\"value\":\"{}\"", usize::from(populated))));
        } else {
            let observation: serde_json::Value =
                serde_json::from_str(&interpreted.envelope).unwrap();
            let status = &observation["payload"]["outcome"]["status"];
            assert_eq!(status["domain_id"], "semaprax.contract.v1");
            assert_eq!(status["code"], 2);
        }
        let c = codegen::emit_c(&program).unwrap();
        crate::settlement::check(
            &c,
            crate::settlement::Carrier::Vec,
            if fail { "semaprax.contract.v1" } else { "" },
            if fail { 2 } else { 0 },
            i64::from(populated),
            "",
        );
        let wasm_path = root.join("program.wasm");
        std::fs::write(&wasm_path, wasm::emit_module(&program).unwrap()).unwrap();
        assert!(crate::backend_tools::command_available("node"));
        let script = r#"
const fs=require('fs');const bytes=fs.readFileSync(process.argv[1]);
const expected=Number(process.argv[2]),fail=process.argv[3]==='true';
let next=1n;const entries=new Map(),key=v=>v.toString();
const read=(v,t)=>{const e=entries.get(key(v));if(!e||e.tag!==t)throw Error('carrier');return e};
const alloc=(t,c,v=[])=>{const h=next++;entries.set(key(h),{tag:t,capacity:c,values:v});return h};
const env={spx_add:(a,b)=>a+b,spx_sub:(a,b)=>a-b,spx_mul:(a,b)=>a*b,spx_div:(a,b)=>a/b,spx_rem:(a,b)=>a%b,spx_neg:a=>-a,
 spx_contract_fail:c=>{throw Error(`contract:${c}`)},
 spx_vec_with_capacity:(t,c)=>alloc(t,Number(c)),
 spx_vec_push:(v,t,b)=>{const e=read(v,t);const a=e.values.concat([b]);entries.delete(key(v));return alloc(t,e.capacity,a)},
 spx_vec_len:(v,t)=>BigInt(read(v,t).values.length),
 spx_vec_capacity:(v,t)=>BigInt(read(v,t).capacity),
 spx_vec_drop:v=>{if(!entries.delete(key(v)))throw Error('double-drop')},
 spx_vec_get:(v,t,i)=>read(v,t).values[Number(i)]};
WebAssembly.instantiate(bytes,{env}).then(({instance})=>{
 let caught=false;try {const result=instance.exports.semaprax_main(); if(fail||result!==BigInt(expected))throw Error('wrong value')}
 catch(e){if(!fail||e.message!=='contract:10')throw e;caught=true}
 if(fail&&!caught)throw Error('missing failure');
 if(entries.size!==0)throw Error(`leaked vector:${entries.size}`)
}).catch(e=>{console.error(e);process.exit(2)});
"#;
        let output = Command::new("node")
            .arg("-e")
            .arg(script)
            .arg(&wasm_path)
            .arg(usize::from(populated).to_string())
            .arg(fail.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn vec_result_length_hostile_hir_refuses_forged_result_root_and_phase() {
    let source = fixture(true, false);
    let parsed = semaprax::check(&source, "vec-result-hostile.spx").unwrap();
    let resolved = hir::resolve(&parsed).unwrap();
    hir::validate(&resolved).unwrap();
    let function_index = resolved
        .functions
        .iter()
        .position(|f| f.id.as_str() == "test.make")
        .unwrap();
    let alien = resolved
        .functions
        .iter()
        .find(|f| f.id.as_str() == "app.main")
        .unwrap()
        .result_id
        .clone();
    let mut forged = resolved.clone();
    let ensures = &mut forged.functions[function_index].ensures[0];
    let hir::ResolvedExprKind::Binary { left, .. } = &mut ensures.kind else {
        panic!("expected a binary postcondition")
    };
    let hir::ResolvedExprKind::Call { args, .. } = &mut left.kind else {
        panic!("expected the compiler-owned length call")
    };
    let hir::ResolvedExprKind::Place(place) = &mut args[0].kind else {
        panic!("expected an authenticated result place")
    };
    place.root = alien.clone();
    assert!(hir::validate(&forged).is_err());

    let mut wrong_operation = resolved.clone();
    let ensures = &mut wrong_operation.functions[function_index].ensures[0];
    let hir::ResolvedExprKind::Binary { left, .. } = &mut ensures.kind else {
        panic!("expected a binary postcondition")
    };
    let hir::ResolvedExprKind::Call { callee, .. } = &mut left.kind else {
        panic!("expected the compiler-owned length call")
    };
    *callee = hir::DeclarationId::new("core.vec.capacity".to_owned());
    assert_eq!(
        hir::validate(&wrong_operation).unwrap_err().code,
        "SPX-H006"
    );

    let mut wrong_phase = resolved.clone();
    let function = &mut wrong_phase.functions[function_index];
    function.requires.push(function.ensures[0].clone());
    assert!(hir::validate(&wrong_phase).is_err());

    let mut wrong_result = resolved;
    wrong_result.functions[function_index].result_id = alien;
    assert!(hir::validate(&wrong_result).is_err());
}
