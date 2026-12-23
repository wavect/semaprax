//! Live-entry limit of generated Web packages (#2952): derived from the
//! program, so a package runs what the interpreter and native C11 run.

use crate::backend_tools::command_available;
use crate::probes::{interpret_main, native_cli};
use crate::temp_dir::TempDir;
use semaprax::{format, parse, wasm};
use std::path::Path;
use std::process::Command;

const RECORD: &str =
    "@id(\"live.p\")\nrecord P { @id(\"live.p.a\") a: string, @id(\"live.p.b\") b: i64 }\n";

fn module(items: &str, main: &str) -> String {
    format!("module test.live;\n{items}@id(\"app.main\")\nfn main() -> i64\n{{\n{main}\n}}\n")
}

fn tuples(count: usize) -> String {
    let lines = (0..count)
        .map(|n| format!("let (s{n}, k{n}) = f({n}); t += string_len(s{n});\n"))
        .collect::<String>();
    module(
        "@id(\"live.f\")\nfn f(n: i64) -> (string, i64) { (\"a\", n) }\n",
        &format!("let mut t = 0;\n{lines}t"),
    )
}

fn records(count: usize) -> String {
    let lines = (0..count)
        .map(|n| {
            format!("let p{n} = f({n}); let s{n} = p{n}.a; t = t + string_len(s{n}) + p{n}.b;\n")
        })
        .collect::<String>();
    module(
        &format!("{RECORD}@id(\"live.f\")\nfn f(n: i64) -> P {{ P {{ a: \"a\", b: n }} }}\n"),
        &format!("let mut t = 0;\n{lines}t"),
    )
}

fn recursive(text: &str, depth: usize) -> String {
    module(
        &format!(
            "{RECORD}@id(\"live.down\")\nfn down(n: i64) -> i64\n{{\n    let p = P {{ a: {text}, b: n }};\n    let s = p.a;\n    if n <= 0 {{ string_len(s) }} else {{ down(n - 1) + string_len(s) }}\n}}\n"
        ),
        &format!("down({depth})"),
    )
}

/// Runs the package with the default limit and returns its `semaprax.js`.
fn web(source: &str, expected: i64) -> String {
    let program = parse(source, Path::new("live.spx")).unwrap();
    let dir = TempDir::new("web-live-entries");
    let output = dir.join("web");
    wasm::build_web(&program, &output).unwrap();
    let loader = std::fs::read_to_string(output.join("semaprax.js")).unwrap();
    std::fs::write(
        output.join("probe.mjs"),
        format!(
            r#"import assert from "node:assert/strict";
import {{ readFile, writeFile }} from "node:fs/promises";
const bytes = await readFile("./app.wasm");
const text = await readFile("./semaprax.js", "utf8");
const edited = async (name, from, to) => {{
  assert.equal(text.split(from).length, 2, from);
  await writeFile(name, text.replace(from, to));
  return import(name);
}};
const {{ instantiateBytes }} = await import("./semaprax.js");
const plain = await instantiateBytes(bytes);
for (let round = 0; round < 3; round++) assert.equal(plain.instance.exports.semaprax_main(), {expected}n);
const derived = text.match(/options\.maxOwnedByteEntries, (\d+), "owned-byte-entry"/);
if (derived !== null) {{
  const limit = Number(derived[1]);
  globalThis.peak = 0;
  const store = "    entries.set(token, owned);\n";
  const counted = await edited("./counted.mjs", store, store + "    globalThis.peak = Math.max(globalThis.peak, entries.size);\n");
  (await counted.instantiateBytes(bytes)).instance.exports.semaprax_main();
  assert.ok(globalThis.peak <= limit, `${{globalThis.peak}} live values exceed ${{limit}}`);
  const run = async options => (await instantiateBytes(bytes, options)).instance.exports.semaprax_main();
  assert.equal(await run({{ maxOwnedByteEntries: limit }}), {expected}n);
  await assert.rejects(run({{ maxOwnedByteEntries: limit + 1 }}), RangeError);
  await assert.rejects(run({{ maxOwnedByteEntries: 2 }}));
  const small = await edited("./small.mjs", "const maxLiveBytes = 67108864;", "const maxLiveBytes = 3;");
  const {{ instance }} = await small.instantiateBytes(bytes);
  assert.throws(() => instance.exports.semaprax_main());
}}
"#
        ),
    )
    .unwrap();
    let node = Command::new("node")
        .arg("probe.mjs")
        .current_dir(&output)
        .output()
        .unwrap();
    assert!(
        node.status.success(),
        "{source}\n{}",
        String::from_utf8_lossy(&node.stderr)
    );
    dir.close().unwrap();
    loader
}

/// Every engine returns `expected`; the result is the package's `semaprax.js`.
fn engines(source: &str, expected: i64) -> String {
    let outcome = interpret_main(source, "live")["payload"]["outcome"].clone();
    assert_eq!(outcome["value"], expected.to_string(), "{outcome}");
    if command_available("clang") {
        let (success, stdout, stderr) = native_cli(source, "live");
        assert!(success, "{stderr}");
        assert_eq!(stdout, expected.to_string());
    }
    let program = parse(source, Path::new("live.spx")).unwrap();
    let canonical = format::canonical(&program);
    let loader = web(source, expected);
    assert_eq!(web(&canonical, expected).len(), loader.len());
    loader
}

fn derived(loader: &str) -> bool {
    loader.contains("const maxLiveBytes = 67108864;")
}

#[test]
fn web_live_entries_follow_the_program() {
    assert!(derived(&engines(&tuples(6), 6)));
    assert!(derived(&engines(&records(9), 45)));
}

#[test]
fn web_live_entries_cover_recursion_and_formats() {
    assert!(derived(&engines(&recursive("\"ab\"", 99), 200)));
    let formatted = recursive("string_format(\"{}{}\", 1, 2)", 59);
    assert!(derived(&engines(&formatted, 120)));
}

#[test]
fn web_live_entries_keep_the_loader_of_a_small_program() {
    let loader = engines(&records(1), 1);
    assert!(!derived(&loader));
    assert!(loader.contains("formatSelected ? 64 : 16, \"owned-byte-entry\""));
}
