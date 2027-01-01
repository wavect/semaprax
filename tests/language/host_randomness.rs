//! Host randomness (`docs/HOST-RANDOMNESS-V1.md`) through the Rust host API, the
//! command line and the default Web package. A controlled provider fixes what the
//! source gives, so each result and each failure is exact.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use crate::backend_tools::command_available;
use crate::web_command_input::Program;
use semaprax::hosted_interpreter::{
    execute_random_source_command, execute_source_command, HostRandom, RandomProvider,
    RandomUnavailable, MAX_RANDOM_BUDGET_BYTES,
};
use semaprax::interpreter::ResolvedEvaluationOutcome as Outcome;
use semaprax::parse;

const UUID: &str = "    let id = host_uuid_v4();\n    println(string_from_utf8(bytes_as_slice(id)));\n    i64_from_usize(byte_len(bytes_as_slice(id)))";
const TWO_UUIDS: &str = "    let first = host_uuid_v4();\n    println(string_from_utf8(bytes_as_slice(first)));\n    let second = host_uuid_v4();\n    i64_from_usize(byte_len(bytes_as_slice(second)))";

fn command(permits: &str, body: &str) -> String {
    format!("module random.probe;\n\npermit {{ {permits} }}\n\n@id(\"main\")\nfn main() -> i64\n    uses {{ {permits} }}\n{{\n{body}\n}}\n")
}

fn random(body: &str) -> String {
    command("process.stdout.write, random.read", body)
}

fn bytes(count: usize) -> String {
    random(&format!(
        "    let drawn = host_random_bytes({count}usize);\n    println(string_from_utf8(bytes_as_slice(drawn)));\n    i64_from_usize(byte_len(bytes_as_slice(drawn)))"
    ))
}

/// Fills with one byte and counts its calls. One that fails writes half first.
struct Fixed {
    byte: u8,
    fails: bool,
    calls: Rc<Cell<usize>>,
}

impl RandomProvider for Fixed {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        self.calls.set(self.calls.get() + 1);
        if self.fails {
            let half = bytes.len() / 2;
            bytes[..half].fill(self.byte);
            return Err(RandomUnavailable);
        }
        bytes.fill(self.byte);
        Ok(())
    }
}

fn grant(byte: u8, fails: bool, budget: usize) -> (HostRandom, Rc<Cell<usize>>) {
    let calls = Rc::new(Cell::new(0));
    let provider = Fixed {
        byte,
        fails,
        calls: Rc::clone(&calls),
    };
    (HostRandom::new(Box::new(provider), budget).unwrap(), calls)
}

/// The value and stdout, or the domain and code of the failure.
fn run(source: &str, random: &mut HostRandom) -> Result<(i64, String), String> {
    let program = parse(source, Path::new("source.spx")).unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap();
    let run = execute_random_source_command(&resolved, "main", &[], random, 100_000).unwrap();
    match run.evaluation.outcome {
        Outcome::ReturnedI64(value) => Ok((value, String::from_utf8(run.stdout).unwrap())),
        Outcome::LanguageFailure(status) => {
            assert!(run.stdout.is_empty());
            Err(format!("{}/{}", status.domain_id(), status.code()))
        }
        other => panic!("{other:?}"),
    }
}

fn failed(code: u32) -> Result<(i64, String), String> {
    Err(format!("semaprax.host-random.v1/{code}"))
}

#[test]
fn a_grant_fixes_what_a_program_draws() {
    let (mut source, calls) = grant(b'Q', false, 20);
    assert_eq!(run(&bytes(4), &mut source), Ok((4, "QQQQ\n".to_owned())));
    assert_eq!((source.remaining(), calls.get()), (16, 1));
    for (byte, text) in [
        (0x00, "00000000-0000-4000-8000-000000000000\n"),
        (0xff, "ffffffff-ffff-4fff-bfff-ffffffffffff\n"),
        (0x5a, "5a5a5a5a-5a5a-4a5a-9a5a-5a5a5a5a5a5a\n"),
    ] {
        let (mut source, _) = grant(byte, false, 16);
        assert_eq!(run(&random(UUID), &mut source), Ok((36, text.to_owned())));
        assert_eq!(source.remaining(), 0);
    }
}

#[test]
fn a_refused_size_or_budget_never_reaches_the_source() {
    for count in [0, 4_097] {
        let (mut source, calls) = grant(b'Q', false, MAX_RANDOM_BUDGET_BYTES);
        assert_eq!(run(&bytes(count), &mut source), failed(1));
        assert_eq!(
            (source.remaining(), calls.get()),
            (MAX_RANDOM_BUDGET_BYTES, 0)
        );
    }
    // Within one run, and across the runs of one grant.
    let (mut source, calls) = grant(b'Q', false, 31);
    assert_eq!(run(&random(TWO_UUIDS), &mut source), failed(2));
    assert_eq!((source.remaining(), calls.get()), (15, 1));
    assert_eq!(run(&random(UUID), &mut source), failed(2));
    assert_eq!((source.remaining(), calls.get()), (15, 1));
    for budget in [0, MAX_RANDOM_BUDGET_BYTES + 1] {
        assert!(HostRandom::system(budget).is_err());
    }
}

#[test]
fn a_failed_source_gives_no_partial_result_and_is_charged() {
    for source in [bytes(8), random(UUID)] {
        let (mut random, calls) = grant(b'Z', true, 64);
        assert_eq!(run(&source, &mut random), failed(3));
        assert_eq!(calls.get(), 1);
        assert!(random.remaining() < 64);
        let shown = format!("{random:?}");
        assert!(shown.contains("remaining"), "{shown}");
        assert!(!shown.contains("Fixed"), "{shown}");
    }
}

#[test]
fn a_permit_and_a_grant_are_both_needed_before_a_run() {
    let program = parse(&random(UUID), Path::new("source.spx")).unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap();
    assert!(execute_source_command(&resolved, "main", &[], None, 100_000).is_err());
    let native = semaprax::codegen::emit_c_with_source_grants(&program).unwrap_err();
    assert_eq!(native.code, "SPX-B103");

    let graph = semaprax::graph::to_json(&program).unwrap();
    assert!(graph.contains("core.host.uuid-v4"));
    assert!(graph.contains("random.read"));

    let other = command("process.stdout.write", "    println(\"no\");\n    0");
    let resolved =
        semaprax::hir::resolve(&parse(&other, Path::new("source.spx")).unwrap()).unwrap();
    let (mut source, calls) = grant(b'Q', false, 64);
    let refusal =
        execute_random_source_command(&resolved, "main", &[], &mut source, 100_000).unwrap_err();
    assert!(refusal[0].message.contains("a grant never adds a permit"));
    assert_eq!((source.remaining(), calls.get()), (64, 0));
}

fn assert_uuid(text: &str) {
    assert_eq!(text.len(), 36, "{text}");
    for (index, byte) in text.bytes().enumerate() {
        let admitted = match index {
            8 | 13 | 18 | 23 => byte == b'-',
            14 => byte == b'4',
            19 => b"89ab".contains(&byte),
            _ => b"0123456789abcdef".contains(&byte),
        };
        assert!(admitted, "{text}");
    }
}

#[test]
fn the_operating_system_answers_a_system_grant() {
    let mut system = HostRandom::system(32).unwrap();
    let (_, first) = run(&random(UUID), &mut system).unwrap();
    let (_, second) = run(&random(UUID), &mut system).unwrap();
    assert_uuid(first.trim_end());
    assert_uuid(second.trim_end());
    assert_ne!(first, second);
    assert_eq!(system.remaining(), 0);
}

#[cfg(unix)]
#[test]
fn the_command_line_needs_its_flag() {
    let source = random(&UUID.replace("i64_from_usize(byte_len(bytes_as_slice(id)))", "0"));
    let program = Program::new(&source);
    let cli = |arguments: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&program.0)
            .args(["run", "source.spx"])
            .args(arguments)
            .output()
            .unwrap()
    };
    let granted = cli(&["--allow-random", "16"]);
    let errors = String::from_utf8_lossy(&granted.stderr);
    assert!(granted.status.success(), "{errors}");
    assert_uuid(String::from_utf8(granted.stdout).unwrap().trim_end());
    let absent = cli(&[]);
    assert_eq!(absent.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&absent.stderr).contains("--allow-random"));
    for refused in [
        &["--allow-random", "0"][..],
        &["--allow-random", "65537"],
        &["--allow-random", "16", "--native"],
    ] {
        let output = cli(refused);
        assert!(!output.status.success(), "{refused:?}");
        assert!(output.stdout.is_empty(), "{refused:?}");
    }
}

/// Prints two calls on one instance for each grant, then the refused grants.
const WEB: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const bytes=await readFile('./app.wasm');
const fills=value=>target=>{target.fill(value)};
const platform=process.argv[2]==='platform';
const grants=platform?[{random:{maxBytes:32}}]:[
  {random:{maxBytes:31,fill:fills(0x51)}},
  {random:{maxBytes:64,fill(target){target.fill(0x5a,0,2);throw Error('ZZZZ')}}},
  {random:{maxBytes:64,fill:async target=>{target.fill(0x5a);throw Error('ZZZZ')}}},
  undefined,{},{random:null},{random:{}},{random:{maxBytes:0}},{random:{maxBytes:65537}},{random:{maxBytes:16,fill:1}}];
for(const options of grants){
  let loaded;
  try{loaded=await instantiateBytes(bytes,options)}catch(error){console.log(error.message);continue}
  const outcomes=[];
  for(let call=0;call<2;call++){
    try{
      const code=loaded.instance.exports.semaprax_main();
      outcomes.push(`${code} ${Buffer.from(loaded.output().stdout)}`.trim());
    }catch(error){
      const status=semanticStatus(error);
      if(status===null)throw error;
      if(String(error.message).includes('ZZ'))throw Error('a provider detail escaped');
      outcomes.push(`${status.domain_id}/${status.code}`);
    }
  }
  console.log(outcomes.join(' then '));
}
"#;

const REFUSED_GRANTS: [&str; 7] = [
    "SEMAPRAX option random is absent: the program permits `random.read` and its host grants no randomness",
    "SEMAPRAX option random is absent: the program permits `random.read` and its host grants no randomness",
    "SEMAPRAX option random is not an object",
    "SEMAPRAX option random.maxBytes is not an integer",
    "SEMAPRAX option random.maxBytes must be between 1 and 65536",
    "SEMAPRAX option random.maxBytes must be between 1 and 65536",
    "SEMAPRAX option random.fill is not a function",
];

#[test]
fn the_web_package_draws_only_on_its_option() {
    let failed = |code: u32| format!("semaprax.host-random.v1/{code}");
    let twice = |code: u32| format!("{0} then {0}", failed(code));
    let uuid = "36 51515151-5151-4151-9151-515151515151";
    let cases = [
        (random(UUID), format!("{uuid} then {}", failed(2)), twice(3)),
        (
            bytes(16),
            format!("16 {} then {}", "Q".repeat(16), failed(2)),
            twice(3),
        ),
        (bytes(0), twice(1), twice(1)),
        (bytes(4_097), twice(1), twice(1)),
    ];
    for (source, drawn, broken) in cases {
        let program = Program::new(&source);
        let text = |name: &str| std::fs::read_to_string(program.0.join("web").join(name)).unwrap();
        assert!(!text("semaprax.js").contains("__SEMAPRAX_RANDOM"));
        assert!(!text("index.html").contains("maxBytes"));
        if command_available("node") {
            let found = program.node(WEB, &[]);
            let mut expected = vec![drawn.as_str(), &broken, &broken];
            expected.extend(REFUSED_GRANTS);
            assert_eq!(found.lines().collect::<Vec<_>>(), expected);
        }
    }
    if command_available("node") {
        let found = Program::new(&random(UUID)).node(WEB, &["platform"]);
        let (first, second) = found.trim_end().split_once(" then ").unwrap();
        assert_uuid(first.strip_prefix("36 ").unwrap());
        assert_uuid(second.strip_prefix("36 ").unwrap());
        assert_ne!(first, second);
    }
}

#[test]
fn an_unused_random_permit_still_requires_a_web_grant() {
    if !command_available("node") {
        return;
    }
    let source = command(
        "process.stdout.write, random.read",
        "    println(\"ready\");\n    0",
    );
    let script = r#"import {readFile} from 'node:fs/promises';
const {instantiateBytes}=await import('./semaprax.js');
try { await instantiateBytes(await readFile('./app.wasm')); throw Error('missing grant accepted'); }
catch (error) { if (!error.message.includes('random is absent')) throw error; }
"#;
    Program::new(&source).node(script, &[]);
}
