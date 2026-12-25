//! The default Web module of a program that prints only literals and `i64`
//! values: no memory, two print imports, and the bytes of the interpreter.

use super::owned_string_loops_v1::support::Fixture;
use super::printing_programs::{main_with, printing};
use crate::backend_tools::command_available;
use semaprax::source_command::OUTPUT_BYTES;
use std::path::Path;
use std::process::Command;
use wasmparser::{Parser, Payload, TypeRef, Validator};

/// Calls `semaprax_main` twice and prints one JSON line for each call.
const CALLS: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const {instance,output}=await instantiateBytes(await readFile('./app.wasm'));
const text=value=>new TextDecoder('utf-8',{fatal:true}).decode(value);
for(let call=0;call<2;call++){
  let end;
  try{end=String(instance.exports.semaprax_main())}
  catch(error){const status=semanticStatus(error);if(status===null)throw error;end=`${status.domain_id} ${status.code}`}
  const {stdout,stderr}=output();
  console.log(JSON.stringify([end,text(stdout),text(stderr)]));
}
"#;

struct Package {
    module: Vec<u8>,
    calls: Option<Vec<[String; 3]>>,
}

fn package(source: &str) -> Package {
    let fixture = Fixture::new(source);
    let web = fixture.root.join("web");
    let program = semaprax::parse(source, Path::new("print-calls.spx")).unwrap();
    semaprax::wasm::build_web(&program, &web).unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    let module = std::fs::read(web.join("app.wasm")).unwrap();
    let calls = command_available("node").then(|| {
        std::fs::write(web.join("probe.mjs"), CALLS).unwrap();
        let output = Command::new("node")
            .current_dir(&web)
            .arg("probe.mjs")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stderr}\n{source}");
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    });
    std::fs::remove_dir_all(&web).unwrap();
    fixture.cleanup();
    Package { module, calls }
}

/// The import names, and whether the module has a memory or a data segment.
fn shape(module: &[u8]) -> (Vec<String>, bool) {
    Validator::new().validate_all(module).unwrap();
    let (mut names, mut stores) = (Vec::new(), false);
    for payload in Parser::new(0).parse_all(module) {
        match payload.unwrap() {
            Payload::ImportSection(section) => {
                for import in section.into_imports() {
                    let import = import.unwrap();
                    assert!(matches!(import.ty, TypeRef::Func(_)));
                    names.push(import.name.to_owned());
                }
            }
            Payload::MemorySection(_) | Payload::DataSection(_) => stores = true,
            _ => {}
        }
    }
    (names, stores)
}

const IMPORTS: [&str; 9] = [
    "spx_add",
    "spx_sub",
    "spx_mul",
    "spx_div",
    "spx_rem",
    "spx_neg",
    "spx_contract_fail",
    "spx_print_literal_v1",
    "spx_print_i64_v1",
];

fn qualifies(source: &str) -> Option<Vec<[String; 3]>> {
    let package = package(source);
    let (names, stores) = shape(&package.module);
    assert_eq!(names, IMPORTS, "{source}");
    assert!(!stores, "{source}");
    package.calls
}

/// The package prints what the interpreter prints, on each of two calls.
fn prints(source: &str, value: i64) {
    let calls = qualifies(source);
    let run = crate::probes::run_cli(source, "print-calls", false);
    let stderr = String::from_utf8(run.stderr).unwrap();
    assert_eq!(run.status.code(), Some(0), "{stderr}\n{source}");
    let stdout = String::from_utf8(run.stdout).unwrap();
    // The value of `main` follows the output, unless a permit for stderr makes it
    // the exit status.
    let stdout = stdout
        .strip_suffix(&format!("{value}\n"))
        .unwrap_or(&stdout);
    for call in calls.into_iter().flatten() {
        assert_eq!(call, [&value.to_string(), stdout, &stderr], "{source}");
    }
}

fn fails(source: &str, status: &str) {
    let calls = qualifies(source);
    let run = crate::probes::run_cli(source, "print-calls", false);
    assert_eq!(run.status.code(), Some(1), "{source}");
    // The interpreter publishes each line at once; a failed call returns none.
    let [stdout, stderr] = [run.stdout, run.stderr].map(|text| String::from_utf8(text).unwrap());
    crate::probes::keeps_output(&stdout, &stderr);
    for call in calls.into_iter().flatten() {
        assert_eq!(call, [status, "", ""], "{source}");
    }
}

#[test]
fn literals_and_numbers_print_without_texts() {
    // Lengths around one word, characters of several bytes, and no bytes.
    prints(
        &printing("    print(\"\");\n    print(\"1234567\");\n    print(\"12345678\");\n    print(\"123456789\");\n    println(\"h\u{e9}llo \u{1f600} w\u{f6}rld\");\n    println(\"\");\n    7"),
        7,
    );
    prints(
        &printing("    let low = -9223372036854775807 - 1;\n    println(string_from_i64(low));\n    println(\"high \" + string_from_i64(9223372036854775807) + \"!\");\n    println(string_format(\"{{{}}} {} {}\", 0, low + 1, 2 * 3));\n    0"),
        0,
    );
    prints(
        &main_with(
            "process.stderr.write, process.stdout.write",
            "",
            "    print(\"out\");\n    eprintln(\"error number \" + string_from_i64(12));\n    println(\"\");\n    0",
        ),
        0,
    );
}

/// The argument is evaluated before any byte of its own print is written.
#[test]
fn a_print_in_an_argument_comes_first() {
    let helper = "@id(\"p.next\")\nfn next(n: i64) -> i64\n    uses { process.stdout.write }\n    requires n >= 0\n    ensures result > n\n{\n    println(\"next \" + string_from_i64(n));\n    n + 1\n}\n\n";
    prints(
        &main_with(
            "process.stdout.write",
            helper,
            "    let mut i = 0;\n    while i < 3 {\n        println(\"a\" + string_from_i64(next(i)) + \"b\" + string_from_i64(next(i + 10)));\n        if i > 0 {\n            print(\"later \");\n        }\n        i += 1;\n    }\n    i",
        ),
        3,
    );
}

#[test]
fn an_early_return_keeps_what_was_printed() {
    let helper = "@id(\"p.find\")\nfn find(limit: i64) -> i64\n    uses { process.stdout.write }\n{\n    let mut i = 0;\n    while i < 10 {\n        if i == limit {\n            println(\"found \" + string_from_i64(i));\n            return i;\n        }\n        i += 1;\n    }\n    println(\"none\");\n    -1\n}\n\n";
    prints(
        &main_with(
            "process.stdout.write",
            helper,
            "    println(string_from_i64(find(4)));\n    find(20) + 1",
        ),
        0,
    );
}

#[test]
fn a_failed_call_publishes_nothing() {
    fails(
        &printing("    println(\"first\");\n    let zero = 0;\n    println(string_from_i64(1 / zero));\n    0"),
        "semaprax.arithmetic.v1 4",
    );
    let loops = |lines: usize| {
        printing(&format!(
            "    let mut i = 0;\n    while i < {lines} {{\n        println(\"{}\");\n        i += 1;\n    }}\n    0",
            "x".repeat(1023)
        ))
    };
    assert_eq!(OUTPUT_BYTES, 16_384 * 1024);
    prints(&loops(16_384), 0);
    fails(&loops(16_385), "semaprax.command-output.v1 1");
}

/// One text anywhere, a count that is read, or another type in a print keeps
/// the module with texts.
#[test]
fn other_programs_keep_the_text_module() {
    for body in [
        "    let name = \"x\";\n    println(name);\n    0",
        "    println(string_from_usize(4usize));\n    0",
        "    let text = \"x\";\n    let bytes = str_as_bytes(string_as_str(text));\n    let count = stdout_write(bytes);\n    i64_from_usize(count)",
    ] {
        let source = printing(body);
        let (names, stores) = shape(&package(&source).module);
        assert!(stores, "{source}");
        assert!(
            !names.iter().any(|name| name.starts_with("spx_print_")),
            "{source}"
        );
    }
}
