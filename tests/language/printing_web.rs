//! Programs that print, in the real web package under Node: the interpreter
//! and native C11 publish the bytes that a successful call returns (#2958).

use super::owned_string_loops_v1::support::Fixture;
use super::printing_programs::{main_with, printing, HELPERS, RECORDS, REPEATED};
use crate::backend_tools::command_available;
use semaprax::source_command::{OUTPUT_BYTES, OUTPUT_MEANING};
use semaprax::wasm::{self, internal_strings::build_toolkit_web_from_source};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

/// Loads the published package as a Node program does, calls `ids` in order on
/// one instance and prints one JSON line per outcome.
const LOADER: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiate}=await import('./semaprax.js');
const bytes=new Uint8Array(await readFile('./app.wasm'));
const imports=WebAssembly.Module.imports(await WebAssembly.compile(bytes));
if(imports.filter(item=>item.name==='output_write').length!==1)throw Error('output import');
const api=await instantiate(bytes);
const text=value=>value===undefined?null:new TextDecoder('utf-8',{fatal:true}).decode(value);
for(const id of process.argv.slice(2)){
  const {kind,value,domain,code,cause,stdout,stderr}=api.call(id);
  console.log(JSON.stringify({kind,value:String(value),failure:domain===undefined?cause:`${domain} ${code}`,stdout:text(stdout),stderr:text(stderr)}));
}
"#;

/// The page of the package with the few browser objects it uses. Submits the
/// form and prints the transcript.
const PAGE: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const found=new Map();
const element=()=>({selectedIndex:0,on:{},append(){},replaceChildren(){},addEventListener(name,act){this.on[name]=act}});
globalThis.document={createElement:element,querySelector(name){if(!found.has(name))found.set(name,element());return found.get(name)}};
globalThis.fetch=async path=>new Response(await readFile(path));
await import('./app.js');
for(let wait=0;wait<500&&found.get('#call-form')===undefined;wait++)await new Promise(done=>setTimeout(done,10));
found.get('#call-form').on.submit({preventDefault(){}});
process.stdout.write(found.get('#transcript').textContent);
"#;

/// Calls `semaprax_main` of the default package three times on one instance and
/// prints the same lines as `LOADER`. A package that cannot print has no `output`.
const MAIN: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const {instance,output=()=>({stdout:new Uint8Array(),stderr:new Uint8Array()})}=await instantiateBytes(await readFile('./app.wasm'));
const text=value=>new TextDecoder('utf-8',{fatal:true}).decode(value);
for(let call=0;call<3;call++){
  let line;
  try{
    const value=String(instance.exports.semaprax_main()),{stdout,stderr}=output();
    line={kind:'success',value,stdout:text(stdout),stderr:text(stderr)};
  }catch(error){
    const status=semanticStatus(error),{stdout,stderr}=output();
    if(status===null)throw error;
    line={kind:'failure',failure:`${status.domain_id} ${status.code}`,sentence:error.message,stdout:text(stdout)||null,stderr:text(stderr)||null};
  }
  console.log(JSON.stringify(line));
}
"#;

/// Calls `semaprax_main` where neither the module, whose memory may not grow, nor
/// the engine has 54,321 bytes left.
const NO_MEMORY: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const {instance}=await instantiateBytes(await readFile('./app.wasm'),{maxMemoryBytes:393216});
globalThis.Uint8Array=new Proxy(Uint8Array,{construct(target,values){
  if(values[0]===54321)throw new RangeError('Array buffer allocation failed');
  return Reflect.construct(target,values);
}});
try{instance.exports.semaprax_main();console.log('returned')}
catch(error){const status=semanticStatus(error);console.log(status===null?String(error):`${status.domain_id} ${status.code}`)}
"#;

#[test]
fn a_web_program_without_memory_reports_the_native_status() {
    if !command_available("node") {
        return;
    }
    let source = "module app.main;\n\n@id(\"main\")\nfn main() -> i64\n{\n    let held = bytes_zeroed(54321usize);\n    i64_from_usize(byte_len(bytes_as_slice(held)))\n}\n";
    let output = main_package(source, |web| node(web, NO_MEMORY, &[]));
    assert_eq!(output, "semaprax.allocation.v1 1\n");
}

/// The script of the default page, with the one browser object it uses.
const DEFAULT_PAGE: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const result={};
globalThis.document={querySelector:()=>result};
globalThis.fetch=async()=>new Response(await readFile('./app.wasm'));
const script=(await readFile('./index.html','utf8')).split('<script type="module">')[1].split('</script>')[0];
const {writeFile}=await import('node:fs/promises');
await writeFile('./page.mjs',script);
await import('./page.mjs');
process.stdout.write(result.value);
"#;

fn main_package<T>(source: &str, check: impl FnOnce(&Path) -> T) -> T {
    let fixture = Fixture::new(source);
    let output = fixture.root.join("web");
    let program = semaprax::parse(source, Path::new("printing.spx")).unwrap();
    wasm::build_web(&program, &output).unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    let result = check(&output);
    std::fs::remove_dir_all(&output).unwrap();
    fixture.cleanup();
    result
}

pub(super) fn main_calls(source: &str) -> Vec<Value> {
    main_package(source, |web| node(web, MAIN, &[]))
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn package<T>(source: &str, ids: &[&str], check: impl FnOnce(&Path) -> T) -> T {
    let fixture = Fixture::new(source);
    let output = fixture.root.join("web");
    let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    build_toolkit_web_from_source(&fixture.source, &output, &ids)
        .unwrap_or_else(|errors| panic!("{errors:?}\n{source}"));
    let result = check(&output);
    std::fs::remove_dir_all(&output).unwrap();
    fixture.cleanup();
    result
}

fn node(directory: &Path, script: &str, arguments: &[&str]) -> String {
    std::fs::write(directory.join("probe.mjs"), script).unwrap();
    let output = Command::new("node")
        .current_dir(directory)
        .arg("probe.mjs")
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// This source needs the default web package. Keep the narrower profile's
/// refusal explicit, including when Node is unavailable.
fn toolkit_refuses(source: &str) {
    let fixture = Fixture::new(source);
    let output = fixture.root.join("web");
    let errors =
        build_toolkit_web_from_source(&fixture.source, &output, &["main".to_owned()]).unwrap_err();
    assert!(errors.iter().any(|d| d.code == "SPX-W111"), "{errors:?}");
    assert!(!output.exists());
    fixture.cleanup();
}

/// The outcomes of calling `ids` in order on one instance.
fn calls(source: &str, exports: &[&str], ids: &[&str]) -> Vec<Value> {
    let lines = package(source, exports, |web| node(web, LOADER, ids));
    lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn run(source: &str, native: bool) -> (Option<i32>, String, String) {
    let output = crate::probes::run_cli(source, "printing-web", native);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn engines() -> Vec<bool> {
    let native = command_available("clang").then_some(true);
    std::iter::once(false).chain(native).collect()
}

/// `main` prints the same bytes on every engine, and again on each call.
fn prints(source: &str, value: i64, stdout: &str) {
    prints_in(source, value, stdout, true);
}

/// [`prints`] without the text profile of Core Wasm, which has no vectors and
/// no `str` literal as an argument (`SPX-W111`): the interpreter, native C11
/// and the default web package.
pub(super) fn default_prints(source: &str, value: i64, stdout: &str) {
    prints_in(source, value, stdout, false);
}

fn prints_in(source: &str, value: i64, stdout: &str, text_profile: bool) {
    for native in engines() {
        // A file with a permit, written or implied by a `println`, is a
        // command: the value of `main` is its exit status and is not printed
        // (every value here is in `0..=255`). A file without one is a
        // calculation: the value is printed and the status is 0.
        let command = !semaprax::parse(source, Path::new("printing.spx"))
            .unwrap()
            .permits
            .is_empty();
        let expected = if command {
            (Some(value as i32), stdout.to_owned(), String::new())
        } else {
            (Some(0), format!("{stdout}{value}\n"), String::new())
        };
        assert_eq!(run(source, native), expected, "native={native}\n{source}");
    }
    if command_available("node") {
        let toolkit = if text_profile {
            calls(source, &["main"], &["main"; 3])
        } else {
            Vec::new()
        };
        for outcome in toolkit.into_iter().chain(main_calls(source)) {
            assert_eq!(outcome["kind"], "success", "{outcome}\n{source}");
            assert_eq!(outcome["value"], value.to_string(), "{source}");
            assert_eq!(outcome["stdout"], stdout, "{source}");
            assert_eq!(outcome["stderr"], "", "{source}");
        }
    }
}

/// `main` fails the same way on every engine. The interpreter and native C11 keep
/// the same output (#3039); a Web package publishes none.
fn fails(source: &str, texts: [&str; 2], failure: &str) {
    fails_in(source, texts, failure, true);
}

/// [`fails`] on the engines of [`default_prints`].
pub(super) fn default_fails(source: &str, texts: [&str; 2], failure: &str) {
    fails_in(source, texts, failure, false);
}

fn fails_in(source: &str, texts: [&str; 2], failure: &str, text_profile: bool) {
    let over_budget = texts == [OVER_BUDGET; 2];
    let mut printed = None;
    for native in engines() {
        let (code, stdout, stderr) = run(source, native);
        if over_budget {
            assert!(stderr.contains(OUTPUT_MEANING), "native={native}: {stderr}");
        }
        assert_eq!(code, Some(1), "native={native}: {stderr}");
        crate::probes::keeps_output(&stdout, &stderr);
        assert!(*printed.get_or_insert(stdout.clone()) == stdout, "{source}");
        let text = texts[usize::from(native)];
        // The native Windows CRT writes diagnostic lines with CRLF.
        assert!(
            stderr.replace("\r\n", "\n").contains(text),
            "native={native}: {stderr}"
        );
    }
    if command_available("node") {
        let toolkit = if text_profile {
            calls(source, &["main"], &["main"; 3])
        } else {
            Vec::new()
        };
        for outcome in toolkit.into_iter().chain(main_calls(source)) {
            assert_eq!(outcome["failure"], failure, "{outcome}\n{source}");
            assert_eq!(outcome["stdout"], Value::Null, "{source}");
            assert_eq!(outcome["stderr"], Value::Null, "{source}");
            // The text profile has no message of its own.
            if over_budget && outcome.get("sentence").is_some() {
                assert_eq!(outcome["sentence"], OUTPUT_MEANING);
            }
        }
    }
}

/// `main` writes more than the 65,536 bytes of the text profile of Core Wasm,
/// whose runtime text is bound by a digest, and at most the 16 MiB of a single
/// file. Every other engine publishes.
fn fails_in_the_text_profile_only(source: &str) {
    for native in engines() {
        let (code, _, stderr) = run(source, native);
        assert_eq!(code, Some(0), "native={native}: {stderr}");
    }
    if command_available("node") {
        for outcome in calls(source, &["main"], &["main"; 3]) {
            assert_eq!(outcome["failure"], "semaprax.command-output.v1 1");
            assert_eq!(outcome["stdout"], Value::Null);
            assert_eq!(outcome["stderr"], Value::Null);
        }
        for outcome in main_calls(source) {
            assert_eq!(outcome["kind"], "success", "{}", outcome["failure"]);
        }
    }
}

fn lines(count: usize) -> String {
    printing(&format!(
        "    let line = \"{}\";\n    for i in 0..{count} {{\n        println(line);\n    }}\n    0",
        "x".repeat(1023)
    ))
}

pub(super) const ARITHMETIC: [&str; 2] = ["semaprax.arithmetic.v1", "checked arithmetic failure"];
const OVER_BUDGET: &str = "semaprax.command-output.v1";
const OVER_BUDGET_STATUS: &str = "semaprax.command-output.v1 1";

/// The channels' lengths and the last byte of stdout after one call.
const LENGTHS: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes}=await import('./semaprax.js');
const {instance,output}=await instantiateBytes(await readFile('./app.wasm'));
instance.exports.semaprax_main();
const {stdout,stderr}=output();
console.log(stdout.length,stderr.length,stdout.at(-1));
"#;

#[test]
fn printed_lines_agree_on_every_engine() {
    prints(&printing("    println(\"hi é\");\n    0"), 0, "hi é\n");
    prints(
        &printing("    println(\"one\");\n    println(\"two\");\n    println(\"\");\n    println(\"three\");\n    7"),
        7,
        "one\ntwo\n\nthree\n",
    );
    prints(
        &main_with(
            "process.stdout.write",
            RECORDS,
            "    let view = \"=\";\n    println(line(\"sum\", string_as_str(view), Point { x: 1, y: 2 }));\n    0",
        ),
        0,
        "sum=3\n",
    );
    // A loop, writers called from `main`, and explicit writes of a named view.
    prints(REPEATED, 0, "start\n0\n1\none2\na=1\nb=2\nlarge\ntotal 6\n");
    // Array bytes are guest memory, not text.
    prints(
        &printing("    let bytes = [111u8, 107u8];\n    let view = array_as_slice(bytes);\n    let count = stdout_write(view);\n    0"),
        0,
        "ok",
    );
}

#[test]
fn the_output_budget_agrees_on_every_engine() {
    let full = format!("{}\n", "x".repeat(1023)).repeat(64);
    assert_eq!(full.len(), 65_536);
    prints(&lines(64), 0, &full);
    fails_in_the_text_profile_only(&lines(65));

    assert_eq!(OUTPUT_BYTES, 16_384 * 1024);
    let most = lines(16_384);
    for native in engines() {
        let (code, stdout, stderr) = run(&most, native);
        assert_eq!(code, Some(0), "native={native}: {stderr}");
        assert_eq!(stdout.len(), OUTPUT_BYTES, "native={native}");
    }
    if command_available("node") {
        let lengths = main_package(&most, |web| node(web, LENGTHS, &[]));
        assert_eq!(lengths, format!("{OUTPUT_BYTES} 0 10\n"));
    }
    fails(&lines(16_385), [OVER_BUDGET; 2], OVER_BUDGET_STATUS);
}

/// The appends run in functions below the loop, so no single call and no single
/// pass is over the budget; only the sum of the nested ones is (#2957).
#[test]
fn nested_appends_share_the_budget_on_every_engine() {
    let text = "x".repeat(2045);
    let twice = "@id(\"p.twice\")\nfn twice(text: borrow str)\n    uses { process.stdout.write }\n{\n    for i in 0..2 {\n        each(text);\n    }\n}\n\n";
    let lines = |count: usize, more: &str| {
        main_with(
            "process.stdout.write",
            &format!("{HELPERS}{twice}"),
            &format!("    let line = \"{text}\";\n    for i in 0..{count} {{\n        twice(string_as_str(line));\n    }}\n{more}    0"),
        )
    };
    let full = format!("<{text}>\n").repeat(32);
    assert_eq!(full.len(), 65_536);
    prints(&lines(16, ""), 0, &full);
    for source in [
        lines(4097, ""),
        // One more byte, written by `main` itself.
        lines(4096, "    println(\"\");\n"),
        // The failing append is the first of its pass.
        lines(
            4095,
            "    println(\"\");\n    twice(string_as_str(line));\n",
        ),
    ] {
        fails(&source, [OVER_BUDGET; 2], OVER_BUDGET_STATUS);
    }
    fails_in_the_text_profile_only(&lines(17, ""));
}

#[test]
fn a_failure_after_output_keeps_it_except_in_a_web_package() {
    let division = "    println(\"first\");\n    let zero = 0;\n    let bad = 1 / zero;\n    println(\"second\");\n    0";
    fails(&printing(division), ARITHMETIC, "semaprax.arithmetic.v1 4");
    // What was printed stays, and the report says how much it is.
    let printed = printing(
        "    println(\"first\");\n    print(\"rest\");\n    let zero = 0;\n    println(\"no\");\n    1 / zero",
    );
    for native in engines() {
        let (code, stdout, stderr) = run(&printed, native);
        assert_eq!(
            (code, stdout.as_str()),
            (Some(1), "first\nrestno\n"),
            "native={native}"
        );
        let line = "  published before the failure: 2 lines (13 bytes) of output\n";
        assert_eq!(stderr.matches(line).count(), 1, "native={native}: {stderr}");
    }
    let contract = printing("    println(\"first\");\n    1").replace(
        "    uses { process.stdout.write }\n",
        "    uses { process.stdout.write }\n    ensures result == 0\n",
    );
    fails(&contract, ["ensures"; 2], "semaprax.contract.v1 2");
}

/// Both channels share the budget, and the failing write may be on stderr.
#[test]
fn both_channels_leave_in_one_successful_call() {
    let both = |text: &str, count: usize| {
        main_with(
            "process.stderr.write, process.stdout.write",
            "",
            &format!("    let note = \"{text}\";\n    for i in 0..{count} {{\n        println(note);\n    }}\n    let bytes = str_as_bytes(string_as_str(note));\n    let count = stderr_write(bytes);\n    0"),
        )
    };
    let small = both("e", 2);
    // The lines fit, and the text on stderr is over the budget.
    let large = both(&"e".repeat(30_000), 559);
    assert!((559 * 30_001..559 * 30_001 + 30_000).contains(&OUTPUT_BYTES));
    for native in engines() {
        assert_eq!(
            run(&small, native),
            (Some(0), "e\ne\n".to_owned(), "e".to_owned())
        );
    }
    if command_available("node") {
        let toolkit = calls(&small, &["main"], &["main"; 2]);
        for outcome in toolkit.into_iter().chain(main_calls(&small)) {
            assert_eq!(outcome["stdout"], "e\ne\n");
            assert_eq!(outcome["stderr"], "e");
        }
    }
    fails(&large, [OVER_BUDGET; 2], OVER_BUDGET_STATUS);
}

/// The module gathers short writes of each channel, and a longer one goes to the
/// host. The bytes keep their order around every change between the two.
#[test]
fn gathered_and_long_writes_keep_their_order_on_every_engine() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    let mut line = \"ab\";\n    for i in 0..13 {\n        for j in 0..7 {\n            println(line);\n            eprint(line);\n            print(string_from_i64(i * 100 + j));\n        }\n        let half = string_from_str(string_as_str(line));\n        line = string_concat(line, half);\n    }\n    for j in 0..3 {\n        print(string_from_i64(j));\n        eprint(\"e\");\n    }\n    0",
    );
    let (mut out, mut err) = (String::new(), String::new());
    for i in 0..13 {
        let line = "ab".repeat(1 << i);
        for j in 0..7 {
            out += &format!("{line}\n{}", i * 100 + j);
            err += &line;
        }
    }
    out += "012";
    err += "eee";
    for native in engines() {
        assert_eq!(
            run(&source, native),
            (Some(0), out.clone(), err.clone()),
            "native={native}"
        );
    }
    if command_available("node") {
        for outcome in main_calls(&source) {
            assert_eq!(outcome["stdout"], out);
            assert_eq!(outcome["stderr"], err);
        }
    }
}

/// A single write has no failure exit in the cleanup plan, yet it fails like
/// repeated ones, releases its owners and leaves the module usable.
#[test]
fn one_text_over_the_limit_fails_on_every_engine() {
    let long = |count: usize| {
        printing(&format!(
            "    let mut text = \"\";\n    for i in 0..{count} {{\n        text += \"{}\";\n    }}\n    text += \"{}\";\n    println(text);\n    0",
            "x".repeat(1024),
            "y".repeat(1023)
        ))
    };
    prints(
        &long(63),
        0,
        &format!("{}{}\n", "x".repeat(63 * 1024), "y".repeat(1023)),
    );
    fails_in_the_text_profile_only(
        &long(63).replace("println(text)", "text += \"z\";\n    println(text)"),
    );
    fails_in_the_text_profile_only(&long(100));
    // A text holds at most what one run may write, so it is over the budget
    // after any other byte. The text profile has no memory for these.
    let status = OVER_BUDGET_STATUS;
    let whole = sized(OUTPUT_BYTES);
    default_fails(
        &printing(&format!(
            "{whole}    print(\"y\");\n    print(text);\n    0"
        )),
        [OVER_BUDGET; 2],
        status,
    );
    // An explicit write, on either channel, beside another live owner.
    for (permit, call) in [
        ("process.stdout.write", "stdout_write"),
        ("process.stderr.write, process.stdout.write", "stderr_write"),
    ] {
        let source = main_with(
            permit,
            "",
            &format!("    let kept = \"kept\";\n{whole}    println(kept);\n    let count = {call}(str_as_bytes(string_as_str(text)));\n    string_len(kept)"),
        );
        default_fails(&source, [OVER_BUDGET; 2], status);
        // The default package holds few live values: a leak would end these.
        if command_available("node") {
            // 64 MiB of live texts is room for three of these.
            let calls = MAIN.replace("call<3", "call<20");
            let output = main_package(&source, |web| node(web, &calls, &[]));
            assert_eq!(output.matches(status).count(), 20, "{output}");
        }
    }
    // A long text that is not written is an ordinary value.
    let unwritten = long(100).replace(
        "println(text);\n    0",
        "println(\"ok\");\n    if string_len(text) == 103423 { 0 } else { 1 }",
    );
    prints(&unwritten, 0, "ok\n");
}

/// Statements that build `text` with exactly `length` bytes by doubling it.
fn sized(length: usize) -> String {
    let doublings = length.ilog2();
    format!(
        "    let mut text = \"x\";\n    for i in 0..{doublings} {{\n        let twin = string_from_str(string_as_str(text));\n        text += twin;\n    }}\n    text += \"{}\";\n",
        "x".repeat(length - (1 << doublings))
    )
}

/// Every size a program can build ends in a checked outcome (#2977).
#[test]
fn every_text_size_ends_with_a_status_on_every_engine() {
    let both = "process.stderr.write, process.stdout.write";
    for (permit, call, newline) in [
        ("process.stdout.write", "println(text);", 1),
        (
            "process.stdout.write",
            "let count = stdout_write(str_as_bytes(string_as_str(text)));",
            0,
        ),
        (
            both,
            "let count = stderr_write(str_as_bytes(string_as_str(text)));",
            0,
        ),
    ] {
        let program =
            |length| main_with(permit, "", &format!("{}    {call}\n    0", sized(length)));
        let exact = program(65_536 - newline);
        let written = "x".repeat(65_536 - newline) + &"\n".repeat(newline);
        if permit == both {
            for native in engines() {
                let expected = (Some(0), String::new(), written.clone());
                assert_eq!(run(&exact, native), expected, "native={native}");
            }
            if command_available("node") {
                let outcome = &calls(&exact, &["main"], &["main"])[0];
                assert_eq!(outcome["stderr"], written);
            }
        } else {
            prints(&exact, 0, &written);
        }
        for length in [65_537 - newline, 1 << 20, 1 << 21] {
            fails_in_the_text_profile_only(&program(length));
        }
    }
    // Reading a long text as bytes is not a write.
    let read = "    let view = string_as_str(text);\n    let bytes = str_as_bytes(view);\n    println(\"ok\");\n    if byte_len(bytes) == 2097152usize { 0 } else { 1 }";
    prints(&printing(&format!("{}{read}", sized(1 << 21))), 0, "ok\n");
    if !command_available("node") {
        return;
    }
    // A copy into `Bytes` keeps the bound of a buffer in the default package.
    let copy = "    let raw = str_as_bytes(string_as_str(text));\n    let kept = bytes_copy(raw);\n    println(\"ok\");\n    0";
    for (length, member, expected) in [
        (1 << 17, "stdout", "ok\n"),
        ((1 << 17) + 1, "failure", "semaprax.byte-buffer.v1 2"),
    ] {
        for outcome in main_calls(&printing(&format!("{}{copy}", sized(length)))) {
            assert_eq!(outcome[member], expected, "{outcome}");
        }
    }
}

/// The larger defaults of a printing module give way to every limit that the
/// embedder sets, also to one that is the default of other modules.
#[test]
fn an_embedder_lowers_the_limits_of_a_printing_module() {
    use wasm::internal_strings::{emit_text_toolkit_module, InternalStringOptions};
    let long = format!("{}    println(text);\n    0", sized(1 << 20));
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.short\")\nfn short() -> i64\n    uses { process.stdout.write }\n{\n    println(\"kept\");\n    0\n}\n\n",
        &long,
    );
    let program = semaprax::check(&source, "limits.spx").unwrap();
    let options = InternalStringOptions::default();
    for (options, limits, failure) in [
        (
            options,
            [16_777_216, 16_777_216, 67_108_864],
            "semaprax.command-output.v1 1",
        ),
        (
            InternalStringOptions {
                max_string_bytes: Some(65_536),
                ..options
            },
            [65_536, 16_777_216, 67_108_864],
            "value_bytes",
        ),
        (
            InternalStringOptions {
                max_live_bytes: Some(1_048_576),
                ..options
            },
            [1_048_576, 1_048_576, 67_108_864],
            "live_bytes",
        ),
        (
            InternalStringOptions {
                max_cumulative_bytes: Some(262_144),
                ..options
            },
            [16_777_216, 16_777_216, 262_144],
            "cumulative_bytes",
        ),
    ] {
        let ids = ["main", "p.short"].map(str::to_owned);
        let module = emit_text_toolkit_module(&program, &ids, options).unwrap();
        let [string, live, cumulative] = limits;
        let shown = format!("\"max_string_bytes\":{string},\"max_live_bytes\":{live},\"max_cumulative_bytes\":{cumulative},");
        assert!(
            module.descriptor().contains(&shown),
            "{}",
            module.descriptor()
        );
        if !command_available("node") {
            continue;
        }
        let fixture = Fixture::new(&source);
        let directory = fixture.root.join("module");
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("app.wasm"), module.wasm_bytes()).unwrap();
        std::fs::write(directory.join("runtime.mjs"), module.runtime_source()).unwrap();
        let script = LOADER.replace("./semaprax.js", "./runtime.mjs");
        let found = node(&directory, &script, &["main", "p.short", "main", "p.short"]);
        for (index, line) in found.lines().enumerate() {
            let outcome: Value = serde_json::from_str(line).unwrap();
            if index % 2 == 0 {
                assert_eq!(outcome["failure"], failure, "{outcome}");
                assert_eq!(outcome["stdout"], Value::Null, "{outcome}");
            } else {
                assert_eq!(outcome["stdout"], "kept\n", "{outcome}");
            }
        }
        assert_eq!(found.lines().count(), 4);
        std::fs::remove_dir_all(&directory).unwrap();
        fixture.cleanup();
    }
}

/// The bytes of a text in a list have no limit of their own either.
#[test]
fn a_long_list_element_ends_with_a_status() {
    // Both lengths are within the 16 MiB of `semaprax run` (#3036).
    for (length, over) in [(65_536, false), (1 << 18, false)] {
        let source = printing(&format!(
            "{}    let rows: Vec<string> = [text];\n    let count = stdout_write(str_as_bytes(rows[0usize]));\n    0",
            sized(length)
        ));
        for native in engines() {
            let (code, stdout, stderr) = run(&source, native);
            assert_eq!(code, Some(i32::from(over)), "native={native}: {stderr}");
            assert_eq!(stdout.is_empty(), over, "native={native}");
            assert_eq!(
                stderr.contains(OVER_BUDGET),
                over,
                "native={native}: {stderr}"
            );
        }
    }
}

/// One instance keeps no byte of an earlier call, whether it succeeded,
/// failed in the source or exceeded the budget.
#[test]
fn one_instance_starts_every_call_with_empty_output() {
    if !command_available("node") {
        return;
    }
    let source = main_with(
        "process.stdout.write",
        &format!(
            "@id(\"p.fail\")\nfn fail(zero: i64) -> i64\n    uses {{ process.stdout.write }}\n{{\n    println(\"lost\");\n    1 / zero\n}}\n\n@id(\"p.divide\")\nfn divide() -> i64\n    uses {{ process.stdout.write }}\n{{\n    fail(0)\n}}\n\n@id(\"p.over\")\nfn over() -> bool\n    uses {{ process.stdout.write }}\n{{\n    let line = \"{}\";\n    for i in 0..70 {{\n        println(line);\n    }}\n    true\n}}\n\n",
            "x".repeat(1023)
        ),
        "    println(\"kept\");\n    println(string_from_i64(2));\n    0",
    );
    let order = ["main", "p.divide", "main", "p.over", "main", "main"];
    let found = calls(&source, &["main", "p.divide", "p.over"], &order);
    let found: Vec<_> = found
        .iter()
        .map(|outcome| outcome["stdout"].as_str().or(outcome["failure"].as_str()))
        .collect();
    let kept = Some("kept\n2\n");
    assert_eq!(
        found,
        [
            kept,
            Some("semaprax.arithmetic.v1 4"),
            kept,
            Some("semaprax.command-output.v1 1"),
            kept,
            kept
        ]
    );
}

#[test]
fn the_package_page_shows_the_output_of_a_call() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    println(\"out\");\n    println(\"more\");\n    let note = \"err\";\n    let bytes = str_as_bytes(string_as_str(note));\n    let count = stderr_write(bytes);\n    3",
    );
    package(&source, &["main"], |web| {
        let read = |name: &str| std::fs::read_to_string(web.join(name)).unwrap();
        let capabilities = "\"capabilities\":[\"process.stderr.write\",\"process.stdout.write\"]";
        assert!(read("semaprax.manifest.json").contains(capabilities));
        assert!(read("semaprax.internal-strings.json").contains(capabilities));
        let declarations = read("semaprax.d.ts");
        assert!(declarations.contains("stdout: Uint8Array; stderr: Uint8Array"));
        assert!(declarations.contains("'semaprax.command-output.v1'"));
        if command_available("node") {
            assert_eq!(
                node(web, PAGE, &[]),
                "err\nout\nmore\n{\n  \"kind\": \"success\",\n  \"value\": \"3\"\n}"
            );
        }
    });
}

/// Vectors, maps and named static views print from the default package, which needs no profile.
#[test]
fn the_default_package_prints_values_outside_the_toolkit() {
    let helpers = "@id(\"p.join\")\nfn join(items: borrow Vec<string>) -> string\n{\n    let mut text = \"\";\n    for item in items {\n        text += item + \";\";\n    }\n    text\n}\n\n";
    let body = "    let fixed = str\"static\";\n    println(fixed);\n    let names: Vec<string> = [\"b\", \"a\"];\n    println(join(names));\n    let mut seen: Map<string, i64> = map_new(4usize);\n    seen[\"k\"] = 5;\n    let five = seen[\"k\"];\n    let numbers = [1, 2, 3];\n    for n in numbers {\n        println(string_from_i64(n) + \"/\" + string_from_i64(n * five));\n    }\n    seen[\"k\"]";
    let source = main_with("process.stdout.write", helpers, body);
    let expected = "static\nb;a;\n1/5\n2/10\n3/15\n";
    for native in engines() {
        assert_eq!(
            run(&source, native),
            // The value of `main`, 5, is the exit status of a file that prints.
            (Some(5), expected.to_owned(), String::new()),
            "native={native}"
        );
    }
    if !command_available("node") {
        return;
    }
    for outcome in main_calls(&source) {
        assert_eq!(outcome["value"], "5", "{outcome}");
        assert_eq!(outcome["stdout"], expected, "{outcome}");
    }
    main_package(&source, |web| {
        assert_eq!(node(web, DEFAULT_PAGE, &[]), format!("{expected}5"));
    });
}

/// The checks of a record's `requires` clauses are functions the compiler adds.
/// A program that prints reaches them too.
#[test]
fn a_printing_program_checks_record_invariants_on_every_engine() {
    let records = "@id(\"p.span\")\nrecord Span {\n    @id(\"p.span.low\")\n    low: i64,\n    @id(\"p.span.high\")\n    high: i64,\n}\n    requires low <= high\n\n";
    let source = |end: i64| {
        main_with(
            "process.stdout.write",
            records,
            &format!("    println(\"first\");\n    let mut span = Span {{ low: 1, high: 4 }};\n    span.low = {end};\n    let next = span with {{ high: 9 }};\n    println(string_from_i64(next.high - next.low));\n    span.low"),
        )
    };
    let short = semaprax::parse(&source(3), Path::new("printing.spx")).unwrap();
    let canonical = semaprax::format::canonical(&short);
    let again = semaprax::parse(&canonical, Path::new("printing.spx")).unwrap();
    let graph = |program| semaprax::graph::to_json(program).unwrap();
    assert_eq!(graph(&short), graph(&again));
    let broken = source(5);
    for native in engines() {
        assert_eq!(
            run(&canonical, native),
            (Some(3), "first\n6\n".to_owned(), String::new()),
            "native={native}"
        );
        let (code, stdout, stderr) = run(&broken, native);
        assert_eq!(
            (code, stdout.as_str()),
            (Some(1), "first\n"),
            "native={native}"
        );
        assert!(stderr.contains("requires low <= high"), "{stderr}");
    }
    if command_available("node") {
        for outcome in main_calls(&canonical) {
            assert_eq!(outcome["value"], "3", "{outcome}");
            assert_eq!(outcome["stdout"], "first\n6\n", "{outcome}");
        }
        for outcome in main_calls(&broken) {
            assert_eq!(outcome["failure"], "semaprax.contract.v1 1", "{outcome}");
            assert_eq!(outcome["stdout"], Value::Null, "{outcome}");
        }
    }
}

/// The page of a failed program says so, with the status when there is one.
#[test]
fn the_page_shows_a_failure_and_no_output() {
    if !command_available("node") {
        return;
    }
    let page = |body: &str| {
        let source = printing(body).replace(
            "    uses { process.stdout.write }\n",
            "    uses { process.stdout.write }\n    ensures result != 7\n",
        );
        main_package(&source, |web| node(web, DEFAULT_PAGE, &[]))
    };
    for printed in ["", "    println(\"first\");\n"] {
        assert_eq!(
            page(&format!("{printed}    let zero = 0;\n    1 / zero")),
            "Failed: SEMAPRAX checked arithmetic failure: invalid division (semaprax.arithmetic.v1 code 4)"
        );
        assert_eq!(
            page(&format!("{printed}    7")),
            "Failed: SEMAPRAX contract failure (semaprax.contract.v1 code 2)"
        );
    }
}

/// A program that may write but does not has an `output` that gives nothing. Its
/// loader has none of the text that stages output.
#[test]
fn a_silent_program_has_an_empty_output() {
    main_package(&printing("    7"), |web| {
        let loader = std::fs::read_to_string(web.join("semaprax.js")).unwrap();
        assert!(!loader.contains("rogramOutput"));
        let page = std::fs::read_to_string(web.join("index.html")).unwrap();
        assert!(!page.contains("output()"));
    });
    for outcome in main_calls(&printing("    7")) {
        assert_eq!(outcome["value"], "7", "{outcome}");
        assert_eq!(outcome["stdout"], "", "{outcome}");
        assert_eq!(outcome["stderr"], "", "{outcome}");
    }
}

/// Packages that cannot publish the output refuse the program and name the
/// ones that can; effects outside the profile stay refused by name.
#[test]
fn refused_packages_name_the_profile_that_prints() {
    let source = printing("    println(\"hi\");\n    0");
    let program = semaprax::parse(&source, Path::new("printing.spx")).unwrap();
    let fixture = Fixture::new(&source);
    let output = fixture.root.join("refused");
    let exports = ["main".to_owned()];
    let writer = main_with(
        "fs.write, process.stdout.write",
        "",
        "    println(\"hi\");\n    0",
    );
    let writer = semaprax::parse(&writer, Path::new("printing.spx")).unwrap();
    for error in [
        wasm::build_web(&writer, &output).unwrap_err(),
        wasm::build_web_with_scalar_exports(&program, &output, &exports).unwrap_err(),
    ] {
        assert_eq!(error.code, "SPX-W116");
        let help = error.help.unwrap();
        assert!(
            help.contains("--profile text-toolkit-v1 --export"),
            "{help}"
        );
    }
    assert!(!output.exists());
    fixture.cleanup();

    // Each stays refused before any module exists.
    for (permits, body, named) in [
        (
            "process.args.read, process.stdout.write",
            "    let count = args_len();\n    println(\"hi\");\n    0",
            Some(("uses `process.args.read`", "`fs.read`")),
        ),
        (
            "process.stdout.write",
            "    let fixed = str\"static\";\n    println(fixed);\n    0",
            None,
        ),
        (
            "process.stdout.write",
            "    let names: Vec<string> = vec_of<string>(\"a\", \"b\");\n    println(vec_str_at(names, 1usize));\n    0",
            None,
        ),
    ] {
        let source = main_with(permits, "", body);
        let program = semaprax::parse(&source, Path::new("printing.spx")).unwrap();
        let error = wasm::internal_strings::emit_text_toolkit_module(
            &program,
            &exports,
            Default::default(),
        )
        .unwrap_err();
        assert_eq!(error.code, "SPX-W111", "{error:?}");
        if let Some((effect, admitted)) = named {
            assert!(error.message.contains(effect), "{error:?}");
            assert!(error.help.unwrap().contains(admitted), "{source}");
        }
    }
}

/// Methods that print, take text and return text, called from a loop.
#[test]
fn methods_in_loops_print_on_every_engine() {
    let classes = r#"@id("p.pen")
class Pen {
    @id("p.pen.width")
    width: i64,

    @id("p.pen.wrap")
    fn wrap(self: Pen, text: string) -> string
    {
        "<" + text + ">"
    }

    @id("p.pen.fits")
    fn fits(self: Pen, text: borrow str) -> bool
    {
        string_len(string_from_str(text)) < self.width
    }

    @id("p.pen.put")
    fn put(self: Pen, text: borrow str) -> i64
        uses { process.stdout.write }
    {
        println(text);
        self.width
    }
}

@id("p.brush")
class Brush : Pen {
    @id("p.brush.coats")
    coats: i64,

    @id("p.brush.paint")
    fn paint(self: Brush, text: borrow str) -> i64
        uses { process.stdout.write }
    {
        let mut sum = 0;
        for i in 0..self.coats {
            sum += super.put(text);
        }
        sum
    }
}

"#;
    let source = |body: &str| main_with("process.stdout.write", classes, body);
    prints(
        &source("    let pen = Pen { width: 6 };\n    let mut text = \"a\";\n    let mut sum = 0;\n    while pen.fits(string_as_str(text)) {\n        sum += pen.put(string_as_str(text));\n        text = pen.wrap(text);\n    }\n    println(text);\n    sum"),
        18,
        "a\n<a>\n<<a>>\n<<<a>>>\n",
    );
    // The budget is the one of the call.
    let line = "x".repeat(1023);
    let lines = |count: usize| {
        source(&format!("    let pen = Pen {{ width: 0 }};\n    let line = \"{line}\";\n    let mut sum = 0;\n    for i in 0..{count} {{\n        sum += pen.put(string_as_str(line));\n    }}\n    sum"))
    };
    prints(&lines(64), 0, &format!("{line}\n").repeat(64));
    fails_in_the_text_profile_only(&lines(65));
    fails(&lines(16_385), [OVER_BUDGET; 2], OVER_BUDGET_STATUS);
    // Inherited methods and `super`.
    prints(
        &source("    let brush = Brush { width: 2, coats: 2 };\n    let text = \"b\";\n    let mut sum = 0;\n    for i in 0..2 {\n        sum += brush.put(string_as_str(text)) + brush.paint(string_as_str(text));\n    }\n    sum"),
        12,
        &"b\n".repeat(6),
    );
}

/// A clause of an inherited method, one behind `super` and an overflow behind
/// `super` have one status on the interpreter, C11 and Core Wasm.
#[test]
fn failures_in_inherited_methods_agree_on_every_engine() {
    let classes = r#"@id("p.gauge")
class Gauge {
    @id("p.gauge.top")
    top: i64,

    @id("p.gauge.set")
    fn set(self: Gauge, to: i64) -> i64
        requires to < 5
        ensures result <= self.top
    {
        to + 1
    }

    @id("p.gauge.grow")
    fn grow(self: Gauge, by: i64) -> i64
    {
        self.top + by
    }
}

@id("p.dial")
class Dial : Gauge {
    @id("p.dial.step")
    step: i64,

    @id("p.dial.set")
    fn set(self: Dial, to: i64) -> i64
    {
        super.set(to * self.step)
    }

    @id("p.dial.grow")
    fn grow(self: Dial, by: i64) -> i64
    {
        super.grow(by) + self.step
    }
}

@id("p.plain")
class Plain : Gauge {
    @id("p.plain.n")
    n: i64,
}

"#;
    let max = i64::MAX;
    for (value, call, texts, status) in [
        (
            "Plain { top: 9, n: 1 }".to_owned(),
            "set(I + 4)",
            ["requires to < 5"; 2],
            "semaprax.contract.v1 1",
        ),
        (
            "Dial { top: 3, step: 2 }".to_owned(),
            "set(I + 1)",
            ["ensures result <= self.top"; 2],
            "semaprax.contract.v1 2",
        ),
        (
            format!("Dial {{ top: {max}, step: 2 }}"),
            "grow(I)",
            ARITHMETIC,
            "semaprax.arithmetic.v1 1",
        ),
    ] {
        let once = call.replace('I', "1");
        let looped = call.replace('I', "i");
        for body in [
            format!("    let it = {value};\n    println(\"x\");\n    it.{once}"),
            format!("    let it = {value};\n    println(\"x\");\n    let mut sum = 0;\n    for i in 0..3 {{\n        sum = it.{looped};\n    }}\n    sum"),
        ] {
            let source = main_with("process.stdout.write", classes, &body);
            fails(&source, texts, status);
        }
    }
}

#[path = "printing_web/angles.rs"]
mod angles;
#[path = "printing_web/basics.rs"]
mod basics;
#[path = "printing_web/byte_scan.rs"]
mod byte_scan;
#[path = "printing_web/byte_transforms.rs"]
mod byte_transforms;
#[path = "printing_web/clash.rs"]
mod clash;
#[path = "printing_web/class_members.rs"]
mod class_members;
#[path = "printing_web/classes.rs"]
mod classes;
#[path = "printing_web/collection.rs"]
mod collection;
#[path = "printing_web/compiled_schema.rs"]
mod compiled_schema;
#[path = "printing_web/everyday.rs"]
mod everyday;
#[path = "printing_web/everyday_classes.rs"]
mod everyday_classes;
#[path = "printing_web/exponential.rs"]
mod exponential;
#[path = "printing_web/field_bounds.rs"]
mod field_bounds;
#[path = "printing_web/field_changes.rs"]
mod field_changes;
#[path = "printing_web/field_vectors.rs"]
mod field_vectors;
#[path = "printing_web/first_four.rs"]
mod first_four;
#[path = "printing_web/first_tries.rs"]
mod first_tries;
#[path = "printing_web/float_texts.rs"]
mod float_texts;
#[path = "printing_web/given_back.rs"]
mod given_back;
#[path = "printing_web/growing_push.rs"]
mod growing_push;
#[path = "printing_web/http_tasks.rs"]
mod http_tasks;
#[path = "printing_web/implied_output.rs"]
mod implied_output;
#[path = "printing_web/inferred_place.rs"]
mod inferred_place;
#[path = "printing_web/inline_views.rs"]
mod inline_views;
#[path = "printing_web/joined.rs"]
mod joined;
#[path = "printing_web/json_values.rs"]
mod json_values;
#[path = "printing_web/lent_rows.rs"]
mod lent_rows;
#[path = "printing_web/list_parts.rs"]
mod list_parts;
#[path = "printing_web/list_values.rs"]
mod list_values;
#[path = "printing_web/loop_invariants.rs"]
mod loop_invariants;
#[path = "printing_web/loops.rs"]
mod loops;
#[path = "printing_web/map_rows.rs"]
mod map_rows;
#[path = "printing_web/native_task_graph.rs"]
mod native_task_graph;
#[path = "printing_web/nested_maps.rs"]
mod nested_maps;
#[path = "printing_web/number.rs"]
mod number;
#[path = "printing_web/old_values.rs"]
mod old_values;
#[path = "printing_web/open_lists.rs"]
mod open_lists;
#[path = "printing_web/owning_outcomes.rs"]
mod owning_outcomes;
#[path = "printing_web/pipeline.rs"]
mod pipeline;
#[path = "printing_web/protocol_bounds.rs"]
mod protocol_bounds;
#[path = "printing_web/quantifier_bounds.rs"]
mod quantifier_bounds;
#[path = "printing_web/quantifier_loans.rs"]
mod quantifier_loans;
#[path = "printing_web/quantifier_names.rs"]
mod quantifier_names;
#[path = "printing_web/refinements.rs"]
mod refinements;
#[path = "printing_web/remainders.rs"]
mod remainders;
#[path = "printing_web/row_vectors.rs"]
mod row_vectors;
#[path = "printing_web/scoped_pair.rs"]
mod scoped_pair;
#[path = "printing_web/scoped_task_counts.rs"]
mod scoped_task_counts;
#[path = "printing_web/scoped_tasks.rs"]
mod scoped_tasks;
#[path = "printing_web/search.rs"]
mod search;
#[path = "printing_web/split.rs"]
mod split;
#[path = "printing_web/statistics.rs"]
mod statistics;
#[path = "printing_web/taken_values.rs"]
mod taken_values;
#[path = "printing_web/task_captures.rs"]
mod task_captures;
#[path = "printing_web/task_generic_captures.rs"]
mod task_generic_captures;
#[path = "printing_web/task_multi_owner_captures.rs"]
mod task_multi_owner_captures;
#[path = "printing_web/task_outer_loans.rs"]
mod task_outer_loans;
#[path = "printing_web/task_reader_cleanup.rs"]
mod task_reader_cleanup;
#[path = "printing_web/task_reader_parity.rs"]
mod task_reader_parity;
#[path = "printing_web/task_reader_workers.rs"]
mod task_reader_workers;
#[path = "printing_web/task_record_captures.rs"]
mod task_record_captures;
#[path = "printing_web/text_copies.rs"]
mod text_copies;
#[path = "printing_web/variant_lists.rs"]
mod variant_lists;
