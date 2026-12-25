//! Live-value limits of generated Web packages, for text (#2952) and for maps
//! and sets (#2960): derived from the program, so a package runs what the
//! interpreter and native C11 run.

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

fn maps(count: usize) -> String {
    let lines = (0..count)
        .map(|n| {
            format!("let mut m{n} = map_new<i64, i64>(2usize); m{n} = map_set<i64, i64>(m{n}, 1, {n});\n")
        })
        .collect::<String>();
    let sum = (0..count)
        .map(|n| format!("t += map_get_or<i64, i64>(m{n}, 1, 0);\n"))
        .collect::<String>();
    module("", &format!("{lines}let mut t = 0;\n{sum}t"))
}

fn recursive_sets(depth: usize) -> String {
    module(
        "@id(\"live.sets\")\nfn sets(n: i64) -> i64\n{\n    let mut s = set_new<i64>(3usize);\n    s = set_insert<i64>(s, n);\n    s = set_insert<i64>(s, 0 - 1);\n    s = set_insert<i64>(s, 0 - 2);\n    s = set_remove<i64>(s, 0 - 2);\n    let below = if n <= 0 { 0 } else { sets(n - 1) };\n    if set_has<i64>(s, n) { below + 1 } else { 0 }\n}\n",
        &format!("sets({depth})"),
    )
}

fn texts(count: usize) -> String {
    let pushes = "    v = vec_push<string>(v, \"abc\");\n".repeat(count);
    module(
        RECORD,
        &format!(
            "    let p = P {{ a: \"x\", b: 1 }};\n    let mut v = vec_with_capacity<string>({count}usize);\n{pushes}    i64_from_usize(vec_len<string>(v)) + p.b"
        ),
    )
}

/// Runs the package with its default limits and returns its `semaprax.js`.
///
/// Every limit the build added must hold the real peak, cannot be raised, and
/// refuses one unit below the peak. Five runs at the exact payload peak show
/// that releases are counted.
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
let serial = 0;
const edited = async (from, to, source = text) => {{
  assert.equal(source.split(from).length, 2, from);
  const name = `./edited-${{serial++}}.mjs`;
  await writeFile(name, source.replace(from, () => to));
  return import(name);
}};
// Without this line the module makes no texts of its own, so the host sees every
// value and can measure the peak. The limits below count for both sides.
const hosted = text.replace("      texts.open(wasmInstance, maxLiveEntries, maxLiveBytes);\n", "");
assert.equal(hosted === text, !text.includes("function createTextMemory("));
const run = async (loader, options, rounds = 1) => {{
  const {{ instance }} = await loader.instantiateBytes(bytes, options);
  for (let round = 0; round < rounds; round++) assert.equal(instance.exports.semaprax_main(), {expected}n);
}};
const loader = await import("./semaprax.js");
await run(loader, {{}}, 3);
const peakOf = async (marker, value) => {{
  globalThis.peak = 0;
  await run(await edited(marker, `${{marker}}\nglobalThis.peak = Math.max(globalThis.peak, ${{value}});\n`, hosted), {{}});
  return globalThis.peak;
}};
const limits = [
  ["maxOwnedByteEntries", /options\.maxOwnedByteEntries, (\d+), /, "    entries.set(token, owned);\n", "entries.size"],
  ["maxOwnedCollections", /options\.maxOwnedCollections, (\d+), /, "size: 0, edge: 0 }});", "collections.size"],
];
for (const [option, pattern, marker, value] of limits) {{
  const found = text.match(pattern);
  if (found === null) continue;
  const limit = Number(found[1]), peak = await peakOf(marker, value);
  assert.ok(peak <= limit, `${{option}}: ${{peak}} live values exceed ${{limit}}`);
  await run(loader, {{ [option]: limit }});
  await assert.rejects(run(loader, {{ [option]: limit + 1 }}), RangeError);
  if (peak > 1) {{
    await run(loader, {{ [option]: peak }}, 5);
    await assert.rejects(run(loader, {{ [option]: peak - 1 }}));
  }}
}}
const payloads = [
  ["const maxLiveBytes = 67108864;", "const maxLiveBytes = ", "    liveBytes += owned.byteLength;\n", "liveBytes"],
  ["const maxCollectionEntries = 1048576;", "const maxCollectionEntries = ", "collectionEntries++;", "collectionEntries"],
];
for (const [declared, prefix, marker, value] of payloads) {{
  if (!text.includes(declared)) continue;
  const peak = await peakOf(marker, value);
  if (peak === 0) continue;
  await run(await edited(declared, `${{prefix}}${{peak}};`), {{}}, 5);
  await assert.rejects(run(await edited(declared, `${{prefix}}${{peak - 1}};`), {{}}));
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
    assert!(loader.contains("const maxLiveBytes = 67108864;"));
    loader.lines().any(|line| {
        line.contains("options.maxOwnedByteEntries, ") && line.contains("owned-byte-entry")
    })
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

#[test]
fn web_live_collections_follow_the_program() {
    let raised = "const maxCollectionEntries = 1048576;";
    let loader = engines(&maps(20), 190);
    assert!(loader.contains(raised));
    assert!(loader.contains("formatSelected ? 64 : 16, \"owned-byte-entry\""));
    assert!(engines(&recursive_sets(99), 100).contains(raised));
}

#[test]
fn web_live_collections_keep_the_loader_of_a_small_program() {
    let loader = engines(&maps(2), 1);
    assert!(!loader.contains("maxCollectionEntries"));
    assert!(loader.contains("boundedLimit(options.maxOwnedCollections, 16, "));
}

#[test]
fn web_text_vectors_have_a_payload_bound() {
    let loader = engines(&texts(20), 21);
    assert!(derived(&loader));
    assert!(loader.contains("options.maxOwnedByteEntries, 1114112, "));
}
