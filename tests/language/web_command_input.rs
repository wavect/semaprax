//! Command-line programs in the default Web package: `instantiateBytes` takes the
//! arguments, standard input and files that `semaprax run` takes from the process, and the
//! interpreter, native C11 and the package give the same status, bytes and failures.
//! Its environment is compared with the declared inputs of `semaprax test`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::backend_tools::command_available;
use semaprax::source_command::{ARGUMENTS_REFUSAL, STDIN_REFUSAL};
use semaprax::{parse, wasm};

static SERIAL: AtomicUsize = AtomicUsize::new(0);

/// Runs `main` twice on one instance: both calls read the same input.
pub(super) const RUN: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const files={};
for(const path of JSON.parse(await readFile('../supplied.json','utf8')))files[path]=await readFile(`../${path}`);
const {instance,output}=await instantiateBytes(await readFile('./app.wasm'),{args:process.argv.slice(2),stdin:await readFile('../stdin'),files});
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

/// Prints the outcome of each set of files.
const FILES: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiate,instantiateBytes,semanticStatus}=await import('./semaprax.js');
const bytes=await readFile('./app.wasm');
globalThis.fetch=async()=>new Response(bytes);
const held=new Uint8Array([97,98]);
const provider={read:()=>({ok:true,bytes:new Uint8Array(3)})};
for(const options of [undefined,{files:{}},{files:{'a/b':'h\u00e9'}},{files:{'a/b':held}},{fileReadText:provider},
  {files:null},{files:['a']},{files:new Map()},{files:{'./a':''}},{files:{'a/b':1}},{files:{'a/b':'\ud800'}},
  {files:{},fileReadText:provider}]){
  const outcomes=[];
  for(const load of [()=>instantiateBytes(bytes,options),()=>instantiate(undefined,options)]){
    try{
      const {instance}=await load();
      held[0]=255;
      outcomes.push(String(instance.exports.semaprax_main()));
      held[0]=97;
    }catch(error){
      const status=semanticStatus(error);
      outcomes.push(status===null?error.message:`${status.domain_id}/${status.code}`);
    }
  }
  if(outcomes[0]!==outcomes[1])throw Error(outcomes.join(' and '));
  console.log(outcomes[0]);
}
"#;

/// Prints the outcome of each environment.
const ENVIRONMENTS: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiate,instantiateBytes,semanticStatus}=await import('./semaprax.js');
const bytes=await readFile('./app.wasm');
globalThis.fetch=async()=>new Response(bytes);
const many=count=>Object.fromEntries(Array.from({length:count},(_,index)=>[`k${index}`,'']));
for(const options of [undefined,{env:{}},{env:{B:'x',A:'h\u00e9'}},{env:{A:'x'.repeat(65535)}},{env:many(256)},
  {env:{A:'x'.repeat(65536)}},{env:many(257)},{env:null},{env:['A=b']},{env:{A:1}},{env:{'A=':''}},{env:{A:'\0'}},
  {env:{A:'\ud800'}}]){
  const outcomes=[];
  for(const load of [()=>instantiateBytes(bytes,options),()=>instantiate(undefined,options)]){
    try{outcomes.push(String((await load()).instance.exports.semaprax_main()))}
    catch(error){
      const status=semanticStatus(error);
      outcomes.push(status===null?error.message:`${status.domain_id}/${status.code}`);
    }
  }
  if(outcomes[0]!==outcomes[1])throw Error(outcomes.join(' and '));
  console.log(outcomes[0]);
}
"#;

/// Lists the environment it is given.
const ENVIRONMENT_SCRIPT: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes}=await import('./semaprax.js');
const env={z:'','\u00e9':'two',NAME:'ann'};
for(const options of [{env},{}]){
  const {instance,output}=await instantiateBytes(await readFile('./app.wasm'),options);
  env.NAME='bob';
  instance.exports.semaprax_main();
  process.stdout.write(output().stdout);
}
"#;

/// Prints the outcome of each time.
const TIMES: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiate,instantiateBytes}=await import('./semaprax.js');
const bytes=await readFile('./app.wasm');
globalThis.fetch=async()=>new Response(bytes);
for(const options of [undefined,...[0,253402300799999,-1,253402300800000,1.5,'5'].map(clockMs=>({clockMs}))]){
  const outcomes=[];
  for(const load of [()=>instantiateBytes(bytes,options),()=>instantiate(undefined,options)]){
    try{
      const {instance,output}=await load();
      const code=instance.exports.semaprax_main();
      outcomes.push(`${code} ${Buffer.from(output().stdout)}`.trim());
    }catch(error){outcomes.push(error.message)}
  }
  if(outcomes[0]!==outcomes[1])throw Error(outcomes.join(' and '));
  console.log(outcomes[0]);
}
"#;

const ENVIRONMENT_PROGRAM: &str = r#"module cli.probe;

permit { process.environment.read, process.stdout.write }

@id("app.listing")
fn listing() -> string
    uses { process.environment.read }
{
    let mut text = "";
    for i in 0usize..env_len() {
        text = string_format("{}{}={};", text, env_name_utf8(i), env_value_utf8(i));
    }
    string_format("{}{}", text, env_get_or("NAME", "world"))
}

@id("app.test")
@given_env("z", "")
@given_env("é", "two")
@given_env("NAME", "ann")
fn test_listing() -> i64
    uses { process.environment.read }
{
    assert(listing() == "NAME=ann;z=;é=two;ann");
    0
}

@id("main")
fn main() -> i64
{
    println(listing());
    0
}
"#;

pub(super) struct Program(pub(super) PathBuf);

impl Program {
    pub(super) fn new(source: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "spx-web-command-input-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("source.spx"), source).unwrap();
        std::fs::write(root.join("supplied.json"), "[]").unwrap();
        let program = parse(source, Path::new("source.spx")).unwrap();
        wasm::build_web(&program, &root.join("web"))
            .unwrap_or_else(|error| panic!("{error:?}\n{source}"));
        Self(root)
    }

    /// Puts these files where `semaprax run` finds them, and gives the package the
    /// same ones.
    fn supply(&self, files: &[(&str, &[u8])]) {
        for (path, bytes) in files {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let paths = files.iter().map(|(path, _)| path).collect::<Vec<_>>();
        std::fs::write(
            self.0.join("supplied.json"),
            serde_json::to_string(&paths).unwrap(),
        )
        .unwrap();
    }

    /// Status, stderr and stdout of one run.
    pub(super) fn run(
        &self,
        native: bool,
        arguments: &[&str],
        stdin: &[u8],
    ) -> (i32, String, String) {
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

    pub(super) fn node(&self, script: &str, arguments: &[&str]) -> String {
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
    /// stderr, or a part of the report of a failure, and the text on stdout. What a
    /// failed run printed stays on stdout; the package gives no output of a failed call.
    pub(super) fn gives(&self, arguments: &[&str], stdin: &[u8], expected: (i32, &str, &str)) {
        self.gives_with_windows(arguments, stdin, expected, expected);
    }

    // The Windows CLI has no scoped filesystem provider. Node receives its
    // own immutable snapshot on every host.
    fn gives_with_windows(
        &self,
        arguments: &[&str],
        stdin: &[u8],
        expected: (i32, &str, &str),
        windows: (i32, &str, &str),
    ) {
        let (code, error, stdout) = if cfg!(windows) { windows } else { expected };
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
            let (code, error, stdout) = expected;
            let stdout = if error.starts_with("\"domain_id\"") {
                ""
            } else {
                stdout
            };
            assert_eq!(
                (found.0, found.1.as_str(), found.2.as_str()),
                (code, error, stdout),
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

/// The input imports bring the byte runtime, whose imports precede those of vectors.
#[test]
fn arguments_beside_a_vector_agree_without_any_text() {
    let program = Program::new(&command(
        "process.args.read",
        "    let mut values: Vec<i64> = [];\n    for i in 0usize..args_len() { values.push(10); }\n    values.push(5);\n    let mut total = 0;\n    for v in values { total += v; }\n    total",
    ));
    program.gives(&[], b"", (5, "", ""));
    program.gives(&["a", "b"], b"", (25, "", ""));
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

const MIB: usize = 1_048_576;

#[test]
fn files_agree_on_every_engine() {
    let program = Program::new(&command(
        "fs.read, process.args.read",
        "    println(file_read_text(arg_utf8(0usize)));\n    0",
    ));
    let long = vec![b'x'; MIB + 1];
    program.supply(&[
        ("data/a.txt", b"one\ntwo"),
        ("data/deep/h\u{e9}.txt", "w\u{f6}rld".as_bytes()),
        ("data/empty", b""),
        ("data/bad", b"a\xff"),
        ("data/long", &long),
    ]);
    let denied = (
        1,
        "\"domain_id\":\"semaprax.filesystem.v1\",\"code\":6,",
        "",
    );
    program.gives_with_windows(&["data/a.txt"], b"", (0, "", "one\ntwo\n"), denied);
    program.gives_with_windows(
        &["data/deep/h\u{e9}.txt"],
        b"",
        (0, "", "w\u{f6}rld\n"),
        denied,
    );
    program.gives_with_windows(&["data/empty"], b"", (0, "", "\n"), denied);
    let text = "\"domain_id\":\"semaprax.text.v1\",\"code\":3,";
    program.gives_with_windows(&["data/bad"], b"", (1, text, ""), denied);
    for (path, code) in [
        ("../data/a.txt", 1),
        ("data//a.txt", 1),
        ("", 1),
        ("data/none", 2),
        ("none/a.txt", 2),
        ("data/long", 4),
        ("data", 7),
        ("data/deep", 7),
        ("data/a.txt/b", 7),
    ] {
        let status = format!("\"domain_id\":\"semaprax.filesystem.v1\",\"code\":{code},");
        program.gives_with_windows(&[path], b"", (1, &status, ""), denied);
    }
}

/// `file_status` answers what the read would meet, and each is one operation.
#[test]
fn file_status_agrees_on_every_engine() {
    let program = Program::new(&command(
        "fs.read, process.args.read",
        "    for i in 0usize..args_len() {\n        let path = arg_utf8(i);\n        let code = file_status(path);\n        if code == 0 {\n            print(file_read_text(path));\n        } else {\n            print(string_from_i64(code));\n        }\n    }\n    println(file_read_text_or(\"data/none\", \"!\"));\n    0",
    ));
    let long = vec![b'x'; MIB + 1];
    program.supply(&[("data/a.txt", b"[a]"), ("data/long", &long)]);
    program.gives_with_windows(
        &[
            "data/a.txt",
            "data/none",
            "data",
            "data/a.txt/b",
            "/a",
            "data/long",
        ],
        b"",
        (0, "", "[a]27714!\n"),
        (0, "", "666666!\n"),
    );

    let counted = Program::new(&command(
        "fs.read, process.args.read",
        "    let checks = match arg_i64(0usize) {\n        Some(n) => n,\n        None => 0,\n    };\n    let mut last = 0;\n    for i in 0..checks { last = file_status(str\"a\"); }\n    println(string_from_i64(last));\n    string_len(file_read_text(str\"a\"))",
    ));
    counted.supply(&[("a", b"abc")]);
    let denied = "\"domain_id\":\"semaprax.filesystem.v1\",\"code\":6,";
    counted.gives_with_windows(&["63"], b"", (3, "", "0\n"), (1, denied, "6\n"));
    let spent = "\"domain_id\":\"semaprax.filesystem.v1\",\"code\":4,";
    counted.gives_with_windows(&["64"], b"", (1, spent, "4\n"), (1, denied, "6\n"));
}

/// Without the option nothing may be read. Its contents are those at the load.
#[test]
fn the_package_checks_its_files() {
    if !command_available("node") {
        return;
    }
    let program = Program::new(&command(
        "fs.read",
        "    string_len(file_read_text(str\"a/b\"))",
    ));
    let object = "SEMAPRAX option files is not an object of files by path";
    let expected = [
        "semaprax.filesystem.v1/6",
        "semaprax.filesystem.v1/2",
        "3",
        "2",
        "3",
        object,
        object,
        object,
        "SEMAPRAX option files has a path that no program reads: \"./a\"",
        "SEMAPRAX option files has no Uint8Array or string for \"a/b\"",
        "SEMAPRAX program input is not well-formed Unicode",
        "SEMAPRAX options files and fileReadText exclude each other",
    ];
    let found = program.node(FILES, &[]);
    assert_eq!(found.lines().collect::<Vec<_>>(), expected);
}

/// `semaprax run` gives no environment, so `semaprax test` stands for the other
/// engines: the test and the package read the same variables.
#[test]
fn the_environment_agrees_with_declared_inputs() {
    let program = Program::new(ENVIRONMENT_PROGRAM);
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&program.0)
        .args(["test", "source.spx"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    if command_available("node") {
        assert_eq!(
            program.node(ENVIRONMENT_SCRIPT, &[]),
            "NAME=ann;z=;\u{e9}=two;ann\nworld\n"
        );
    }
}

#[test]
fn the_package_checks_its_environment() {
    if !command_available("node") {
        return;
    }
    let program = Program::new(&command(
        "process.environment.read",
        "    let first = env_value_utf8(0usize);\n    i64_from_usize(env_len()) * 100000 + string_len(string_from_str(first))",
    ));
    let object = "SEMAPRAX option env is not an object of strings by name";
    let limit = "SEMAPRAX option env has at most 256 variables and 65536 bytes of names and values together";
    let expected = [
        "semaprax.environment-input.v1/1",
        "semaprax.environment-input.v1/1",
        "200003",
        "165535",
        "25600000",
        limit,
        limit,
        object,
        object,
        "SEMAPRAX option env has no string for \"A\"",
        "SEMAPRAX option env has an invalid name or value: \"A=\"",
        "SEMAPRAX option env has an invalid name or value: \"A\"",
        "SEMAPRAX program input is not well-formed Unicode",
    ];
    let found = program.node(ENVIRONMENTS, &[]);
    assert_eq!(found.lines().collect::<Vec<_>>(), expected);
}

/// The embedder supplies the one time of an instance, as the host of the other
/// engines does, and a program without a time does not start.
#[test]
fn the_time_agrees_with_the_interpreter() {
    let source = command(
        "clock.read, process.stdout.write",
        "    let now = clock_read();\n    println(string_from_i64(now));\n    if clock_read() == now { 0 } else { 1 }",
    );
    let program = Program::new(&source);
    let resolved =
        semaprax::hir::resolve(&parse(&source, Path::new("source.spx")).unwrap()).unwrap();
    let mut expected = Vec::new();
    for (time, reason) in [
        (None, "SEMAPRAX option clockMs is absent: "),
        (Some(0), ""),
        (Some(253_402_300_799_999), ""),
        (Some(-1), "SEMAPRAX option clockMs: "),
        (Some(253_402_300_800_000), "SEMAPRAX option clockMs: "),
    ] {
        let run = semaprax::hosted_interpreter::execute_source_command_at(
            &resolved,
            "main",
            &[],
            None,
            time,
            10_000,
        );
        expected.push(match run {
            Ok(run) => format!("0 {}", String::from_utf8(run.stdout).unwrap().trim()),
            Err(errors) => format!("{reason}{}", errors[0].message),
        });
    }
    for _ in 0..2 {
        expected.push("SEMAPRAX option clockMs is not an integer".to_owned());
    }
    // The page is a host with a clock of its own.
    let page = std::fs::read_to_string(program.0.join("web/index.html")).unwrap();
    assert!(page.contains("{ clockMs: Date.now() }"));
    if command_available("node") {
        let found = program.node(TIMES, &[]);
        assert_eq!(found.lines().collect::<Vec<_>>(), expected);
    }
}

const BYTE_ITEMS: &str = r#"module cli.probe;

permit { process.args.read, process.stdout.write }

@id("app.filled")
fn filled() -> Vec<Bytes>
{
    let none = vec_with_capacity<Bytes>(3usize);
    let one = vec_push<Bytes>(none, bytes_set(bytes_zeroed(3usize), 2usize, 9u8));
    let two = vec_push<Bytes>(one, bytes_zeroed(0usize));
    vec_push<Bytes>(two, bytes_zeroed(40usize))
}

@id("app.size")
fn size(item: own Bytes) -> i64
{
    let view = bytes_as_slice(item);
    let last = match byte_get(view, 2usize) { Some(byte) => i64_from_u8(byte), None => 100, };
    byte_len(view) as i64 + last
}

@id("main")
fn main() -> i64
{
    let mut total = 0;
    let items = vec_into_iter<Bytes>(filled());
    for own item in items { total = total + size(item); 0 }
    println(string_from_i64(total));
    match own iter_next<Bytes>(vec_into_iter<Bytes>(filled())) {
        IterStep::Done {} => 0,
        IterStep::Yield { item, rest } => size(item) + 5,
    }
}
"#;

/// The rest of an iterator that is not finished ends with its scope.
#[test]
fn a_consuming_iterator_over_bytes_agrees_on_every_engine() {
    Program::new(BYTE_ITEMS).gives(&[], b"", (17, "", "152\n"));
}

const BYTE_ROWS: &str = r#"module cli.probe;

permit { process.args.read, process.stdout.write }

@id("app.line")
record Line {
    @id("app.line.id") id: Bytes,
    @id("app.line.label") label: Bytes,
    @id("app.line.quantity") quantity: i64,
}

@id("app.filled")
fn filled() -> Vec<Line>
{
    let none = vec_with_capacity<Line>(2usize);
    let one = vec_push<Line>(none, Line { id: bytes_zeroed(3usize), label: bytes_zeroed(0usize), quantity: 0 - 7 });
    vec_push<Line>(one, Line { id: bytes_zeroed(1usize), label: bytes_zeroed(5usize), quantity: 4 })
}

@id("app.weight")
fn weight(line: own Line) -> i64
{
    match own line {
        Line { id, label, quantity } => {
            byte_len(bytes_as_slice(id)) as i64 * 100 + byte_len(bytes_as_slice(label)) as i64 * 10 + quantity
        },
    }
}

@id("main")
fn main() -> i64
{
    let held = filled();
    let mut total = vec_len<Line>(held) as i64;
    let lines = vec_into_iter<Line>(filled());
    for own line in lines { total = total + weight(line); 0 }
    println(string_from_i64(total));
    match own iter_next<Line>(vec_into_iter<Line>(held)) {
        IterStep::Done {} => 0,
        IterStep::Yield { item, rest } => weight(item) - 200,
    }
}
"#;

/// Rows of two `Bytes` and one number stay with the host, which ends the last ones.
#[test]
fn rows_of_two_byte_values_agree_on_every_engine() {
    Program::new(BYTE_ROWS).gives(&[], b"", (93, "", "449\n"));
}

const BYTE_BOXES: &str = r#"module cli.probe;

permit { process.args.read, process.stdout.write }

@id("app.size")
fn size(value: own Box<Bytes>) -> i64
{
    let inner = box_into_inner<Bytes>(value);
    byte_len(bytes_as_slice(inner)) as i64
}

@id("app.dropped")
fn dropped(value: own Box<Bytes>) -> i64
{
    1
}

@id("main")
fn main() -> i64
{
    let first = box_new<Bytes>(bytes_zeroed(30usize));
    let second = box_new<Bytes>(bytes_zeroed(0usize));
    let third = box_new<Bytes>(bytes_zeroed(5usize));
    println("boxed");
    size(first) + size(second) + dropped(third)
}
"#;

#[test]
fn a_box_that_owns_bytes_agrees_on_every_engine() {
    Program::new(BYTE_BOXES).gives(&[], b"", (31, "", "boxed\n"));
}

const LISTS: &str = r#"module cli.probe;

permit { process.args.read, process.stdout.write }

@id("app.row")
record Row { @id("app.row.name") name: string, @id("app.row.size") size: i64 }

@id("app.build")
fn build(n: i64, items: List<i64>) -> List<i64>
{
    if n == 0 { items } else { build(n - 1, list_cons(n, items)) }
}

@id("app.sum")
fn sum(items: List<i64>, so_far: i64) -> i64
{
    match list_uncons(items) {
        ListStep::Nil {} => so_far,
        ListStep::Cons { head, tail } => sum(tail, so_far + head),
    }
}

@id("app.total")
fn total(size: i64) -> i64
{
    let row = Row { name: string_format("<{}>", size), size: size };
    let items = build(row.size, list_nil());
    let left = list_cons(1000000, items);
    let right = list_cons(string_len(row.name), items);
    sum(left, 0) + sum(right, 0)
}

@id("main")
fn main() -> i64
{
    let mut totals: Vec<i64> = [];
    for i in 0usize..args_len() {
        match arg_i64(i) {
            Some(size) => { totals.push(total(size)); },
            None => {},
        }
        println(string_format("{} of {}", totals.len(), i));
    }
    let mut all = 0;
    for value in totals { all += value; }
    println(string_from_i64(all));
    0
}
"#;

/// The cells of a list live in the memory of the texts and vectors beside it.
#[test]
fn lists_beside_other_values_agree_on_every_engine() {
    let program = Program::new(LISTS);
    program.gives(&[], b"", (0, "", "0\n"));
    program.gives(
        &["3", "x", "200"],
        b"",
        (0, "", "1 of 0\n1 of 1\n2 of 2\n2040220\n"),
    );

    // More cells than one block holds, up to the longest list and one call past it.
    let source = |calls: usize| {
        let chain = (0..calls)
            .map(|at| format!("    let l{} = grow(204, l{at});\n", at + 1))
            .collect::<String>();
        format!("module cli.probe;\n\npermit {{ process.args.read, process.stdout.write }}\n\n@id(\"app.grow\")\nfn grow(n: i64, l: List<i64>) -> List<i64>\n{{\n    if n == 0 {{ l }} else {{ grow(n - 1, list_cons(n, l)) }}\n}}\n\n@id(\"main\")\nfn main() -> i64\n{{\n    let l0 = list_nil();\n{chain}    println(\"built\");\n    match list_uncons(l{calls}) {{\n        ListStep::Nil {{}} => 9,\n        ListStep::Cons {{ head, tail }} => head,\n    }}\n}}\n")
    };
    Program::new(&source(40)).gives(&[], b"", (1, "", "built\n"));
    let limit = "\"domain_id\":\"semaprax.runtime.v1\",\"code\":2,";
    Program::new(&source(41)).gives(&[], b"", (1, limit, ""));

    // A map brings text and byte data, whose frames and literals lie where the
    // heap of a module with nothing but lists starts.
    let beside = source(40)
        .replace("    let l0", "    let mut seen = map_new<string, i64>(256usize);\n    seen.insert(string_from_i64(7), 5);\n    let l0")
        .replace("=> head,", "=> head + seen.len() as i64,");
    Program::new(&beside).gives(&[], b"", (2, "", "built\n"));
}

/// Writing files has no place in a Web package, also beside input.
#[test]
fn other_effects_stay_refused() {
    for (permits, body, code) in [
        (
            "fs.read, fs.write, process.args.read",
            "    println(file_read_text(arg_utf8(0usize)));\n    0",
            "SPX-W116",
        ),
        (
            "fs.write, process.args.read",
            "    i64_from_usize(args_len())",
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

/// The program and the functions that only its host can call share one module.
#[test]
fn functions_that_take_a_resource_work_beside_output_and_input() {
    const TOKEN: &str =
        "@id(\"cli.token\")\nresource Token {\n    @id(\"cli.token.drop\")\n    drop trivial;\n}\n";
    const FUNCTIONS: &str = "\n@id(\"cli.hold\")\nfn hold(token: own Token, n: i64) -> i64\n{\n    n + 1\n}\n\n@id(\"cli.pass\")\nfn pass(token: own Token) -> Token\n{\n    token\n}\n";
    const SCRIPT: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes}=await import('./semaprax.js');
const {instance,output,owned}=await instantiateBytes(await readFile('./app.wasm'),{args:['a','bc']});
const seen=[];
for(let round=0;round<2;round++){
  seen.push(String(instance.exports.semaprax_main()),Buffer.from(output?.().stdout??[]).toString().trim());
  if(owned===undefined)continue;
  const adopt=()=>owned.adopt(owned.prepareTrustedAdoption({}));
  const passed=owned.invoke('semaprax_owned_1',[adopt()],'resource');
  seen.push(String(owned.invoke('semaprax_owned_0',[passed.value,41n],'i64').value));
  seen.push(owned.invoke('semaprax_owned_0',[adopt(),(1n<<63n)-1n],'i64').status.domain_id);
  seen.push(String(owned.liveHandleCount()));
}
process.stdout.write(seen.join(' '));
"#;
    let print = "    let mut all: Vec<string> = [];\n    for i in 0usize..args_len() { all.push(string_from_str(arg_utf8(i))); }\n    println(all.join(\"+\"));\n    3";
    for (permits, body, functions, round) in [
        (
            "process.args.read, process.stdout.write",
            print,
            FUNCTIONS,
            "3 a+bc 42 semaprax.arithmetic.v1 0",
        ),
        (
            "process.args.read, process.stdout.write",
            print,
            "",
            "3 a+bc",
        ),
        (
            "process.args.read",
            "    i64_from_usize(args_len())",
            FUNCTIONS,
            "2  42 semaprax.arithmetic.v1 0",
        ),
    ] {
        let program = Program::new(&format!("{}\n{TOKEN}{functions}", command(permits, body)));
        if command_available("node") {
            assert_eq!(program.node(SCRIPT, &[]), format!("{round} {round}"));
        }
    }

    // The adapters know one resource.
    let second = TOKEN.replace("oken", "icket");
    let source = format!(
        "{}\n{TOKEN}\n{second}{FUNCTIONS}",
        command("process.stdout.write", "    println(\"a\");\n    0")
    );
    let program = parse(&source, Path::new("source.spx")).unwrap();
    let output = std::env::temp_dir().join(format!("spx-web-resource-{}", std::process::id()));
    let error = wasm::build_web(&program, &output).unwrap_err();
    assert_eq!(error.code, "SPX-W111", "{error:?}");
    assert!(!output.exists());
}
