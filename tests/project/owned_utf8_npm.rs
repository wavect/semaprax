use crate::npm_package::{self, artifacts};
use std::fs;
use std::process::Command;

use semaprax::project::{
    derive_public_api_descriptor, prepare_owned_data_npm_build, PublicApiSubject,
    PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
};

const FACT: &str = "sha256:2222222222222222222222222222222222222222222222222222222222222222";
const SOURCE: &str = "module utf8.npm;\n@id(\"bytes.raw\") fn raw(value: borrow Slice<u8>) -> Bytes { bytes_copy(value) }\n@id(\"utf8.greeting\") fn greeting() -> string { \"hello\\u{0}世界\" }\n@id(\"utf8.inspect\") fn inspect(value: borrow str, prefix: borrow str) -> bool { !str_is_empty(value) && str_starts_with(value, prefix) && str_contains(value, prefix) }\n@id(\"utf8.length\") fn length(value: borrow str) -> i64 { str_len_bytes(value) }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";

fn subject() -> PublicApiSubject<'static> {
    PublicApiSubject {
        project_schema: PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
        project_revision: FACT,
        workspace_revision: FACT,
        project_graph_digest: FACT,
    }
}

#[test]
fn v10_npm_maps_only_string_results_to_fatal_decoded_js_strings() {
    let checked = semaprax::check(SOURCE, "owned-utf8-npm.spx").unwrap();
    let program = semaprax::hir::resolve(&checked).unwrap();
    let selected = vec![
        "bytes.raw".to_owned(),
        "utf8.greeting".to_owned(),
        "utf8.inspect".to_owned(),
        "utf8.length".to_owned(),
    ];
    let descriptor = derive_public_api_descriptor(&program, &selected, subject()).unwrap();
    let build = prepare_owned_data_npm_build(
        &program,
        &descriptor,
        "owned-utf8",
        "1.0.0",
        40 * 1024 * 1024,
    )
    .unwrap();
    build.verify().unwrap();

    let package = artifacts(&build);
    let runtime = npm_package::text(&package, "semaprax.js");
    assert!(runtime.contains("TextDecoder(\"utf-8\",{fatal:true,ignoreBOM:true})"));
    assert!(runtime.contains("case \"owned-utf8\""));
    let declarations = npm_package::text(&package, "semaprax.bindings.d.ts");
    assert!(declarations.contains("readonly \"utf8.greeting\": () => string;"));
    assert!(declarations.contains("readonly \"bytes.raw\": (arg0: Uint8Array) => Uint8Array;"));

    let directory = npm_package::install("owned-utf8", package);
    fs::write(
        directory.join("contract.mjs"),
        "import fs from 'node:fs';import instantiate from './semaprax.bindings.js';const wasm=new Uint8Array(fs.readFileSync(new URL('./app.wasm',import.meta.url)));const api=await instantiate(wasm);const text=api.functions['utf8.greeting']();if(typeof text!=='string'||text!=='hello\\0世界')throw Error('string mapping');const starts=api.functions['utf8.inspect']('hello','he'),middle=api.functions['utf8.inspect']('hello','ell');if(starts!==true||middle!==false)throw Error(`borrowed text operations: ${starts}/${middle}`);const input=new Uint8Array([0xff,0xc3,0x28]);const raw=api.functions['bytes.raw'](input);if(!(raw instanceof Uint8Array)||raw.length!==3||raw[0]!==0xff)throw Error('Bytes decoded');let rejected=false;try{api.functions['utf8.length']('x\\ud800y')}catch(error){rejected=error instanceof TypeError}if(!rejected)throw Error('unpaired UTF-16 admitted');console.log('owned-utf8-ok');\n",
    )
    .unwrap();
    let output = Command::new("node")
        .arg("contract.mjs")
        .current_dir(directory.path())
        .output()
        .expect("Node is required by the owned-UTF8 npm boundary gate");
    directory.close().unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
