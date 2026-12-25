//! Command-line programs in the default Web package: `instantiateBytes` takes the
//! arguments and standard input that `semaprax run` takes from the process, and the
//! interpreter, native C11 and the package give the same status, bytes and failures.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::backend_tools::command_available;
use semaprax::source_command::{ARGUMENTS_REFUSAL, STDIN_REFUSAL};
use semaprax::{parse, wasm};

static SERIAL: AtomicUsize = AtomicUsize::new(0);

/// Runs `main` twice on one instance: both calls read the same input.
const RUN: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const {instance,output}=await instantiateBytes(await readFile('./app.wasm'),{args:process.argv.slice(2),stdin:await readFile('../stdin')});
const call=()=>{
  try{return {code:Number(instance.exports.semaprax_main()),...output?.()}}
  catch(error){const status=semanticStatus(error);if(status===null)throw error;return {code:1,failure:`"domain_id":"${status.domain_id}","code":${status.code},`}}
};
const text=({code,failure,stdout,stderr})=>JSON.stringify([code,failure??Buffer.from(stderr??[]).toString(),Buffer.from(stdout??[]).toString()]);
const first=text(call()),second=text(call());
if(first!==second)throw Error(`${first} then ${second}`);
process.stdout.write(first);
"#;

/// Prints the outcome of each set of options.
const OPTIONS: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiate,instantiateBytes}=await import('./semaprax.js');
const bytes=await readFile('./app.wasm');
globalThis.fetch=async()=>new Response(bytes);
const full=16777216;
for(const options of [undefined,{},{args:['a'],stdin:'b\u00e9'},{args:['a','b'],stdin:new Uint8Array([99])},
  {args:Array(17).fill('a')},{args:['a\0']},{args:['a'.repeat(full),'b']},{args:['a'],stdin:new Uint8Array(full)},
  {stdin:'\u00e9'.repeat(full/2+1)},{args:[1]},{args:'a'},{stdin:5},{args:['\ud800']}]){
  const outcomes=[];
  for(const load of [()=>instantiateBytes(bytes,options),()=>instantiate(undefined,options)]){
    try{outcomes.push(String((await load()).instance.exports.semaprax_main()))}catch(error){outcomes.push(error.message)}
  }
  if(outcomes[0]!==outcomes[1])throw Error(outcomes.join(' and '));
  console.log(outcomes[0]);
}
"#;

struct Program(PathBuf);

impl Program {
    fn new(source: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "spx-web-command-input-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("source.spx"), source).unwrap();
        let program = parse(source, Path::new("source.spx")).unwrap();
        wasm::build_web(&program, &root.join("web"))
            .unwrap_or_else(|error| panic!("{error:?}\n{source}"));
        Self(root)
    }

    /// Status, stderr and stdout of one run.
    fn run(&self, native: bool, arguments: &[&str], stdin: &[u8]) -> (i32, String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command.current_dir(&self.0).args(["run", "source.spx"]);
        if native {
            command.arg("--native");
        }
        let mut child = command
            .arg("--")
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A program without the permit never reads: a closed pipe is fine.
        let _ = child.stdin.take().unwrap().write_all(stdin);
        let output = child.wait_with_output().unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8(output.stderr).unwrap(),
            String::from_utf8(output.stdout).unwrap(),
        )
    }

    fn node(&self, script: &str, arguments: &[&str]) -> String {
        let web = self.0.join("web");
        std::fs::write(web.join("probe.mjs"), script).unwrap();
        let output = Command::new("node")
            .current_dir(web)
            .arg("probe.mjs")
            .args(arguments)
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// The outcome is `expected` on every engine: the status, then the text on
    /// stderr, or a part of the report of a failure, and the text on stdout.
    fn gives(&self, arguments: &[&str], stdin: &[u8], expected: (i32, &str, &str)) {
        let (code, error, stdout) = expected;
        let fails = error.starts_with("\"domain_id\"");
        for native in [false, true] {
            if native && !command_available("clang") {
                continue;
            }
            let found = self.run(native, arguments, stdin);
            let (status, stderr) = (found.0, &found.1);
            assert_eq!((status, found.2.as_str()), (code, stdout), "{stderr}");
            if !fails {
                assert_eq!(stderr, error, "native={native}");
            } else if !native {
                assert!(stderr.contains(error), "{stderr}");
            }
        }
        if command_available("node") {
            std::fs::write(self.0.join("stdin"), stdin).unwrap();
            let line = self.node(RUN, arguments);
            let found: (i32, String, String) = serde_json::from_str(&line).unwrap();
            assert_eq!(
                (found.0, found.1.as_str(), found.2.as_str()),
                expected,
                "web {arguments:?}"
            );
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn command(permits: &str, body: &str) -> String {
    format!("module cli.probe;\n\npermit {{ {permits} }}\n\n@id(\"main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
}

#[test]
fn arguments_agree_on_every_engine() {
    let program = Program::new(&command(
        "process.args.read",
        "    for i in 0usize..args_len() {\n        let text: string = arg_utf8(i);\n        println(string_format(\"{}={}\", i, text));\n    }\n    match arg_i64(0usize) {\n        Some(n) => n,\n        None => {\n            eprintln(\"no number\");\n            2\n        },\n    }",
    ));
    program.gives(&[], b"", (2, "no number\n", ""));
    program.gives(&["7"], b"", (7, "", "0=7\n"));
    program.gives(
        &["9", "", "h\u{e9}llo w\u{f6}rld", "--flag"],
        b"",
        (9, "", "0=9\n1=\n2=h\u{e9}llo w\u{f6}rld\n3=--flag\n"),
    );
    program.gives(&["x"], b"", (2, "no number\n", "0=x\n"));
}

#[test]
fn standard_input_agrees_on_every_engine() {
    let text = Program::new(&command(
        "process.args.read, process.stdin.read",
        "    let wanted: string = arg_utf8(0usize);\n    let lines: Vec<string> = string_lines(stdin_text());\n    let mut hits = 0;\n    for line in lines {\n        if line.contains(wanted) {\n            println(line);\n            hits += 1;\n        }\n    }\n    if hits == 0 { 1 } else { 0 }",
    ));
    text.gives(&["a"], b"abc\nxyz\nca", (0, "", "abc\nca\n"));
    text.gives(&["a"], b"", (1, "", ""));
    // Input that is no text, and an argument that is not there.
    let convert = "\"domain_id\":\"semaprax.convert.v1\",\"code\":1,";
    text.gives(&["a"], b"a\xffb", (1, convert, ""));
    let index = "\"domain_id\":\"semaprax.command-input.v1\",\"code\":1,";
    text.gives(&[], b"a", (1, index, ""));

    // Bytes, more of them than an owned buffer holds, in a program that is silent.
    let bytes = Program::new(&command(
        "process.stdin.read",
        "    let input = stdin_read();\n    let view = bytes_as_slice(input);\n    let mut count = 0;\n    for byte in view {\n        if byte == 255u8 { count += 1; }\n    }\n    if byte_len(view) == 200001usize { count } else { 99 }",
    ));
    let mut input = vec![1_u8; 200_001];
    for at in [0, 70_000, 200_000] {
        input[at] = 255;
    }
    bytes.gives(&[], &input, (3, "", ""));
    bytes.gives(&[], b"", (99, "", ""));
}

/// Absent options are empty input, and the rest are refused before `main` runs.
#[test]
fn the_package_checks_its_options() {
    if !command_available("node") {
        return;
    }
    let program = Program::new(&command(
        "process.args.read, process.stdin.read",
        "    let input = stdin_read();\n    i64_from_usize(args_len() * 100usize + byte_len(bytes_as_slice(input)))",
    ));
    let array = "SEMAPRAX option args is not an array of strings";
    let expected = [
        "0",
        "0",
        "103",
        "201",
        "SEMAPRAX single-file command accepts at most 16 arguments",
        "command-line program arguments must not contain NUL bytes",
        ARGUMENTS_REFUSAL,
        STDIN_REFUSAL,
        STDIN_REFUSAL,
        array,
        array,
        "SEMAPRAX option stdin is not a Uint8Array or a string",
        "SEMAPRAX program input is not well-formed Unicode",
    ];
    let found = program.node(OPTIONS, &[]);
    assert_eq!(found.lines().collect::<Vec<_>>(), expected);
}

/// Files and the clock have no place in a Web package, also beside input.
#[test]
fn other_effects_stay_refused() {
    for (permits, body, code) in [
        (
            "fs.read, process.args.read",
            "    println(file_read_text(arg_utf8(0usize)));\n    0",
            "SPX-W116",
        ),
        (
            "clock.read, process.args.read",
            "    if args_len() == 0usize { 0 } else { clock_read() }",
            "SPX-W114",
        ),
    ] {
        let source = command(permits, body);
        let program = parse(&source, Path::new("source.spx")).unwrap();
        let output = std::env::temp_dir().join(format!("spx-web-refused-{}", std::process::id()));
        let error = wasm::build_web(&program, &output).unwrap_err();
        assert_eq!(error.code, code, "{error:?}");
        assert!(error.help.unwrap().contains("`process.stdin.read`"));
        assert!(!output.exists());
    }
}
