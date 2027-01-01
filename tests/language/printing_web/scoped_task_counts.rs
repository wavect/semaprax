//! Each scoped task starts exactly as often, and in the same order, on every
//! reference schedule (#4144). The interpreter reports its own call trace. Native C and the
//! published Wasm get a probe at each checked function entry, added to copies
//! of the generated artifacts here. The ordinary artifacts run as controls.
use super::{command_available, default_fails, default_prints, main_package, node, ARITHMETIC};
use crate::temp_dir::TempDir;
use semaprax::{codegen, hir, parse};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

/// A diamond (`seed` to `left` and `right` to `merge`) beside an unrelated task.
const DIAMOND: &str = r#"module app.main;

@id("counts.seed")
fn seed(x: i64) -> i64 { x + 1 }

@id("counts.left")
fn left(x: i64) -> i64 { x * 2 }

@id("counts.right")
fn right(x: i64) -> i64 { x * 3 }

@id("counts.other")
fn other(x: i64) -> i64 { x - 4 }

@id("counts.merge")
fn merge(a: i64, b: i64) -> i64 { a + b }

@id("main")
fn main() -> i64 {
    let n = 6;
    if n > 0 {
        tasks {
            let s = seed(n);
            let a = left(s);
            let b = right(s);
            let u = other(11);
            let j = merge(a, b);
            join j
        }
    } else {
        9
    }
}
"#;

/// A function's trace number is its position here plus one. Zero is no call.
const IDS: [&str; 6] = [
    "main",
    "counts.seed",
    "counts.left",
    "counts.right",
    "counts.other",
    "counts.merge",
];
const TRACE_EXPORT: &str = "counts.trace";

fn number(id: &str) -> usize {
    1 + IDS.iter().position(|known| *known == id).unwrap()
}

#[test]
fn successful_diamond_starts_each_of_five_tasks_once() {
    default_prints(DIAMOND, 35, "");
    same_calls(DIAMOND, Ok(35), &IDS);
}

#[test]
fn second_task_failure_starts_no_later_task() {
    // `right` would also fail, with another status, if it were started.
    let source = DIAMOND
        .replace("x * 2", "12 / (x - 7)")
        .replace("x * 3", "12 % (x - 7)");
    default_fails(&source, ARITHMETIC, "semaprax.arithmetic.v1 4");
    same_calls(&source, Err(4), &["main", "counts.seed", "counts.left"]);
}

#[test]
fn untaken_branch_starts_no_task() {
    let source = DIAMOND.replace("n > 0", "n > 6");
    default_prints(&source, 9, "");
    same_calls(&source, Ok(9), &["main"]);
}

/// `outcome` is the value, or the code of the selected arithmetic failure.
fn same_calls(source: &str, outcome: Result<i64, u32>, expected: &[&str]) {
    assert_eq!(interpreted(source, outcome), expected, "interpreter");
    let numbers: Vec<usize> = expected.iter().map(|id| number(id)).collect();
    if command_available("clang") {
        assert_eq!(native(source, outcome, 1), numbers, "native reference");
        // Other ready work can start before cancellation reaches it. No task
        // may repeat or run after a failed dependency.
        let mut parallel = native(source, outcome, 4);
        parallel.sort_unstable();
        if outcome.is_err() {
            assert!(parallel.starts_with(&[1, 2, 3]), "{parallel:?}");
            assert!(
                parallel[3..].iter().all(|n| [4, 5].contains(n)),
                "{parallel:?}"
            );
            assert!(parallel.windows(2).all(|p| p[0] != p[1]));
        } else {
            assert_eq!(parallel, numbers);
        }
    }
    if command_available("node") {
        // Two calls on one instance: the second starts from a clean state.
        assert_eq!(wasm(source, outcome), [numbers.clone(), numbers], "wasm");
    }
}

fn interpreted(source: &str, outcome: Result<i64, u32>) -> Vec<String> {
    let dir = TempDir::new("task-counts");
    let path = dir.join("main.spx");
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("run")
        .arg(&path)
        .args(["--call-trace", "64"])
        .output()
        .unwrap();
    dir.close().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    let trace: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
    assert_eq!(trace["schema"], "semaprax.call-trace.v1");
    assert_eq!(trace["omitted"], 0);
    let events = trace["events"].as_array().unwrap();
    let last = events.last().unwrap();
    assert_eq!(last["function"], "main");
    match outcome {
        Ok(value) => {
            assert_eq!(output.status.code(), Some(0), "{stderr}");
            assert_eq!(output.stdout, format!("{value}\n").as_bytes());
            assert_eq!(last["event"], "return");
        }
        Err(code) => {
            assert_eq!(output.status.code(), Some(1), "{stderr}");
            assert_eq!(last["event"], "fail");
            assert_eq!(last["domain_id"], "semaprax.arithmetic.v1");
            assert_eq!(last["code"], code);
        }
    }
    events
        .iter()
        .filter(|event| event["event"] == "enter")
        .map(|event| event["function"].as_str().unwrap().to_owned())
        .collect()
}

const NATIVE_PROBE: &str = r#"#include <stdio.h>
#include <stdlib.h>
static int task_calls[64];
#include <stdatomic.h>
static atomic_int task_call_count;
static void task_entered(int function) {
    int index = atomic_fetch_add(&task_call_count, 1);
    if (index >= 64) abort();
    task_calls[index] = function;
}
static void task_report(void) {
    fprintf(stderr, "calls=");
    for (int i = 0; i < task_call_count; ++i) fprintf(stderr, "%d,", task_calls[i]);
    fprintf(stderr, "\n");
}
"#;

fn native(source: &str, outcome: Result<i64, u32>, workers: usize) -> Vec<usize> {
    let program = parse(source, Path::new("counts.spx")).unwrap();
    let mut c = codegen::emit_c(&program).unwrap();
    for id in IDS {
        let symbol = crate::native_names::declaration(id);
        let start = format!("static __attribute__((unused)) spx_status_token {symbol}(");
        let definitions: Vec<String> = c
            .lines()
            .filter(|line| line.starts_with(&start) && line.ends_with("*spx_result_out) {"))
            .map(str::to_owned)
            .collect();
        assert_eq!(definitions.len(), 1, "{id}");
        let probed = format!("{} task_entered({});", definitions[0], number(id));
        c = c.replace(&definitions[0], &probed);
    }
    let entry = "int main(void) {";
    assert_eq!(c.matches(entry).count(), 1);
    let c = c.replace(entry, &format!("{entry} if (atexit(task_report)) abort();"));

    let dir = TempDir::new("task-counts");
    let exe = dir.join(format!("counts{}", std::env::consts::EXE_SUFFIX));
    codegen::compile_native_executable(
        &format!("#define SPX_TASK_WORKERS {workers}\n{NATIVE_PROBE}{c}"),
        &exe,
    )
    .unwrap();
    let output = Command::new(&exe).output().unwrap();
    dir.close().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    let mut lines: Vec<&str> = stderr.lines().collect();
    let calls = lines.pop().unwrap().strip_prefix("calls=").unwrap();
    match outcome {
        Ok(value) => {
            assert_eq!(output.status.code(), Some(0), "{stderr}");
            assert_eq!(stdout.trim_end(), value.to_string());
            assert!(lines.is_empty(), "{stderr}");
        }
        Err(code) => {
            assert_eq!(code, 4, "only the division message is known here");
            assert_eq!(output.status.code(), Some(71), "{stderr}");
            assert_eq!(stdout, "");
            assert_eq!(
                lines,
                ["SEMAPRAX checked arithmetic failure: invalid division"]
            );
        }
    }
    calls
        .split_terminator(',')
        .map(|call| call.parse().unwrap())
        .collect()
}

/// Uses the package's own host imports. Its loader would refuse the probed
/// bytes, whose digest differs from that of the published module.
const WASM_PROBE: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {imports,semanticStatus}=await import('./semaprax.js');
const module=await WebAssembly.compile(await readFile('./counts.wasm'));
if(WebAssembly.Module.imports(module).some(item=>item.kind!=='function'))throw Error('unexpected import');
const {exports}=await WebAssembly.instantiate(module,imports);
const trace=exports['counts.trace'];
for(let run=0;run<2;run++){
  trace.value=0n;
  const line={};
  try{line.value=String(exports.semaprax_main())}
  catch(error){
    const status=semanticStatus(error);
    if(status===null)throw error;
    line.failure=`${status.domain_id} ${status.code}`;
  }
  line.calls=[];
  for(let rest=trace.value;rest!==0n;rest=BigInt.asUintN(64,rest)>>4n)line.calls.unshift(Number(rest&15n));
  console.log(JSON.stringify(line));
}
"#;

fn wasm(source: &str, outcome: Result<i64, u32>) -> Vec<Vec<usize>> {
    let program = parse(source, Path::new("counts.spx")).unwrap();
    // The emitter writes one body per resolved function, in this order, and
    // then the exported wrapper of `main`.
    let numbers: Vec<usize> = hir::resolve(&program)
        .unwrap()
        .functions
        .iter()
        .map(|function| number(function.id.as_str()))
        .collect();
    assert_eq!(numbers.len(), IDS.len());
    let output = main_package(source, |web| {
        let module = std::fs::read(web.join("app.wasm")).unwrap();
        std::fs::write(web.join("counts.wasm"), probed_module(&module, &numbers)).unwrap();
        node(web, WASM_PROBE, &[])
    });
    output
        .lines()
        .map(|line| {
            let line: Value = serde_json::from_str(line).unwrap();
            match outcome {
                Ok(value) => assert_eq!(line["value"], value.to_string(), "{line}"),
                Err(code) => {
                    assert_eq!(line["failure"], format!("semaprax.arithmetic.v1 {code}"));
                }
            }
            serde_json::from_value(line["calls"].clone()).unwrap()
        })
        .collect()
}

fn read_leb(bytes: &[u8], at: &mut usize) -> usize {
    let (mut value, mut shift) = (0, 0);
    loop {
        let byte = bytes[*at];
        *at += 1;
        value |= usize::from(byte & 127) << shift;
        if byte < 128 {
            return value;
        }
        shift += 7;
    }
}

fn write_leb(mut value: usize, out: &mut Vec<u8>) {
    while value > 127 {
        out.push((value & 127) as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Adds one exported mutable `i64` and, at the entry of each function, appends
/// that function's number to it as four bits. No function index moves.
fn probed_module(module: &[u8], numbers: &[usize]) -> Vec<u8> {
    let mut out = module[..8].to_vec();
    let mut at = 8;
    let mut trace = None;
    let mut seen = Vec::new();
    while at < module.len() {
        let id = module[at];
        at += 1;
        let size = read_leb(module, &mut at);
        let section = &module[at..at + size];
        at += size;
        let mut contents = Vec::new();
        let mut inner = 0;
        match id {
            // Globals and exports: one more entry at the end.
            6 | 7 => {
                let count = read_leb(section, &mut inner);
                write_leb(count + 1, &mut contents);
                contents.extend_from_slice(&section[inner..]);
                if id == 6 {
                    trace = Some(count);
                    // (global (mut i64) (i64.const 0))
                    contents.extend_from_slice(&[0x7e, 0x01, 0x42, 0x00, 0x0b]);
                } else {
                    write_leb(TRACE_EXPORT.len(), &mut contents);
                    contents.extend_from_slice(TRACE_EXPORT.as_bytes());
                    contents.push(0x03);
                    write_leb(trace.unwrap(), &mut contents);
                }
                seen.push(id);
            }
            10 => {
                let count = read_leb(section, &mut inner);
                assert_eq!(count, numbers.len() + 1, "functions and the main wrapper");
                write_leb(count, &mut contents);
                for index in 0..count {
                    let size = read_leb(section, &mut inner);
                    let body = &section[inner..inner + size];
                    inner += size;
                    let mut start = 0;
                    for _ in 0..read_leb(body, &mut start) {
                        read_leb(body, &mut start);
                        start += 1; // a scalar value type is one byte
                    }
                    let mut probed = body[..start].to_vec();
                    if let Some(number) = numbers.get(index) {
                        assert!((1..16).contains(number));
                        // trace = (trace << 4) | number
                        probed.push(0x23);
                        write_leb(trace.unwrap(), &mut probed);
                        probed.extend_from_slice(&[0x42, 4, 0x86, 0x42, *number as u8, 0x84]);
                        probed.push(0x24);
                        write_leb(trace.unwrap(), &mut probed);
                    }
                    probed.extend_from_slice(&body[start..]);
                    write_leb(probed.len(), &mut contents);
                    contents.extend_from_slice(&probed);
                }
                assert_eq!(inner, section.len());
                seen.push(id);
            }
            _ => contents.extend_from_slice(section),
        }
        out.push(id);
        write_leb(contents.len(), &mut out);
        out.extend_from_slice(&contents);
    }
    assert_eq!(seen, [6, 7, 10]);
    out
}
