//! One bound for a text on every engine (#2999): a join up to 16 MiB succeeds,
//! a longer one ends with one status, a file text holds up to 1 MiB, and the
//! default Web package builds a program that uses only text.

use crate::backend::Binary;
use crate::backend_tools::command_available;
use crate::runtime_limits::{interpret, refuse};
use crate::temp_dir::TempDir;
use semaprax::{codegen, format, graph, hir, wasm};
use std::path::Path;
use std::process::Command;
#[cfg(unix)]
use std::process::Output;

/// Owners of other kinds beside the failing operation, and a loop that ends an
/// iteration early, which selects the exact cleanup routes.
const BESIDE: &str = "    let kept = string_from_i64(7);\n    let mut words = map_new(4usize);\n    words = map_add(words, \"a\", 1);\n    for i in 0..3 {\n        if i == 1 { continue; } else { }\n    }\n";
const LONGEST: usize = 16_777_216;

fn module(items: &str, body: &str) -> String {
    format!("module app.main;\n{items}@id(\"main\")\nfn main() -> i64\n{{\n{body}}}\n")
}

/// `text` holds `1 << doublings` bytes.
fn doubled(doublings: u32) -> String {
    format!("    let mut text = \"x\";\n    for i in 0..{doublings} {{\n        let twin = string_from_str(string_as_str(text));\n        text += twin;\n    }}\n")
}

/// Builds the default Web package and runs `script`, which has `loader`,
/// `bytes` and `call(options)`: the value or the status of one run.
fn web(source: &str, script: &str) -> String {
    let program = semaprax::check(source, "texts.spx").unwrap();
    let dir = TempDir::new("long-texts-web");
    let output = dir.join("web");
    wasm::build_web(&program, &output).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    std::fs::write(
        output.join("probe.mjs"),
        format!(
            r#"import {{ readFile }} from "node:fs/promises";
const loader = await import("./semaprax.js");
const bytes = await readFile("./app.wasm");
const call = async (options, rounds = 1) => {{
  const {{ instance }} = await loader.instantiateBytes(bytes, options);
  let line;
  for (let round = 0; round < rounds; round++) {{
    try {{ line = String(instance.exports.semaprax_main()); }}
    catch (error) {{
      const status = loader.semanticStatus(error);
      if (status === null) throw error;
      line = `${{status.domain_id}}/${{status.code}}`;
    }}
  }}
  console.log(line);
}};
{script}
"#
        ),
    )
    .unwrap();
    let out = Command::new("node")
        .current_dir(&output)
        .arg("probe.mjs")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}\n{source}");
    String::from_utf8(out.stdout).unwrap()
}

/// Every engine prints `value` for `source`, also after formatting.
fn returns(label: &str, source: &str, value: i64) {
    let program = semaprax::check(source, "texts.spx").unwrap_or_else(|e| panic!("{e:?}"));
    let text = format::canonical(&program);
    let again = semaprax::check(&text, "texts.spx").unwrap();
    assert_eq!(
        graph::to_json(&again).unwrap(),
        graph::to_json(&semaprax::check(&format::canonical(&again), "texts.spx").unwrap()).unwrap()
    );
    assert_eq!(
        graph::revision(&program),
        graph::revision(&again),
        "{label}"
    );
    let out = interpret(source);
    let line = format!("{value}\n");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        line,
        "{label} {out:?}"
    );
    if command_available("clang") {
        let c = codegen::emit_hir_c(&hir::resolve(&program).unwrap()).unwrap();
        let out = Binary::program(label, &c, Some("-O1"))
            .command()
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            line,
            "{label} {out:?}"
        );
    }
    if command_available("node") {
        assert_eq!(web(source, "await call({}, 3);"), line, "{label}");
    }
}

/// Every engine ends `source` with `status` and has released its owners: the
/// Web package fails alike eight times on one instance with few live values.
fn fails(label: &str, source: &str, status: &str) {
    refuse(label, source, status);
    if command_available("node") {
        assert_eq!(
            web(source, "await call({}, 8);"),
            format!("{status}\n"),
            "{label}"
        );
    }
}

#[test]
fn a_join_over_the_longest_text_has_one_status_on_every_engine() {
    let join = "@id(\"app.join\")\nfn join(left: string, right: string) -> string\n{\n    let beside = \"beside\";\n    let joined = string_concat(left, right);\n    if string_len(beside) == 6 { joined } else { \"\" }\n}\n";
    for (label, items, last) in [
        (
            "append",
            "",
            "    text = string_concat(text, TAIL);\n    let size = string_len(text);\n",
        ),
        (
            "join",
            "",
            "    let all = string_concat(TAIL, text);\n    let size = string_len(all);\n",
        ),
        (
            "call",
            join,
            "    let size = string_len(join(text, TAIL));\n",
        ),
        (
            "chain",
            "",
            "    let size = string_len(text + TAIL + \"\");\n",
        ),
    ] {
        let source = |doublings, tail: &str| {
            let body = format!(
                "{BESIDE}{}{}    size + string_len(kept) + map_get_or(words, \"a\", 0) - 2\n",
                doubled(doublings),
                last.replace("TAIL", tail)
            );
            module(items, &body)
        };
        // The call holds five copies of the text, and a Web package holds at
        // most 64 MiB of text at once.
        let doublings = if label == "call" { 23 } else { 24 };
        returns(label, &source(doublings, "\"\""), 1 << doublings);
        fails(label, &source(24, "\"y\""), "semaprax.runtime.v1/3");
    }
}

#[test]
fn a_literal_format_over_the_longest_text_keeps_its_own_status() {
    let source = |tail: &str| {
        let body = format!(
            "{BESIDE}{}    let all = string_format(\"{{}}{tail}\", text);\n    string_len(all) + string_len(kept) + map_get_or(words, \"a\", 0) - 2\n",
            doubled(24)
        );
        module("", &body)
    };
    returns("format", &source(""), LONGEST as i64);
    fails("format", &source("y"), "semaprax.string-format.v1/1");
}

/// A `Bytes` value keeps its own smaller bound.
#[test]
fn a_copy_of_a_long_text_fails_alike_in_the_default_web_package() {
    let source = |doublings| {
        module("", &format!("{BESIDE}{}    let all = bytes_copy(str_as_bytes(string_as_str(text)));\n    i64_from_usize(byte_len(bytes_as_slice(all))) + string_len(kept) + map_get_or(words, \"a\", 0) - 2\n", doubled(doublings)))
    };
    returns("copy", &source(17), 131_072);
    fails("copy", &source(18), "semaprax.byte-buffer.v1/2");
    // Views and ranges of a longer text are read in place.
    let view = format!("{BESIDE}{}    let bytes = str_as_bytes(string_as_str(text));\n    let part = byte_range(bytes, 200000usize, 262144usize);\n    let last = match byte_get(part, 62143usize) {{ Option::Some {{ value }} => i64_from_u8(value), Option::None {{}} => 0, }};\n    i64_from_usize(byte_len(bytes)) + i64_from_usize(byte_len(part)) + last + string_len(kept) + map_get_or(words, \"a\", 0) - 2\n", doubled(18));
    returns("view", &module("", &view), 262_144 + 62_144 + 120);
}

/// A parser of 1 MiB of lines, as in the benchmark of #2999, with longer lines.
#[test]
fn a_program_with_only_text_builds_and_runs_as_a_default_web_package() {
    let lines = format!(
        "@id(\"app.input\")\nfn input() -> string\n{{\n    let mut text = \"\";\n    let mut i = 0;\n    while string_len(text) < 1048576 {{\n        text = string_concat(text, \"{}\");\n        text = string_concat(text, string_from_i64(i));\n        text = string_concat(text, \"\\n\");\n        i = i + 1;\n        0\n    }}\n    text\n}}\n",
        "field ".repeat(100)
    );
    returns(
        "scalar_text",
        &module(&lines, "    string_len(input())\n"),
        1_049_170,
    );
    let parse = "    let text = input();\n    let size = string_len(text);\n    let mut start = 0;\n    let mut total = 0;\n    while start < size {\n        let end = string_find(text, \"\\n\", start);\n        let amount = match string_to_i64(string_slice(text, start + 600, end)) { Option::Some { value } => value, Option::None {} => 0, };\n        total = total + amount;\n        start = end + 1;\n        0\n    }\n    total\n";
    returns("line_parse", &module(&lines, parse), 1_505_980);
    // Equality, conditions and other scalar text operations take the same way.
    returns(
        "scalar_operations",
        &module("", "    let a = \"héllo\";\n    let b = \"hé\" + \"llo\";\n    if a == b && string_starts_with(a, \"hé\") && string_contains(b, \"ll\") { string_len_chars(a) } else { 0 }\n"),
        5,
    );
}

/// Runs the program below on both command engines with a file of `length`
/// bytes.
#[cfg(unix)]
fn read(source: &str, arguments: &[&str], length: usize) -> Vec<Output> {
    let dir = TempDir::new("long-texts-file");
    std::fs::write(dir.join("app.spx"), source).unwrap();
    std::fs::write(dir.join("data.txt"), "x".repeat(length)).unwrap();
    let engines: &[&[&str]] = if command_available("clang") {
        &[&[], &["--native"]]
    } else {
        &[&[]]
    };
    engines
        .iter()
        .map(|engine| {
            Command::new(env!("CARGO_BIN_EXE_semaprax"))
                .current_dir(&dir)
                .args(["run", "app.spx"])
                .args(*engine)
                .args(arguments)
                .output()
                .unwrap()
        })
        .collect()
}

/// `count` reads of `data.txt`; the program prints the bytes they hold.
fn reads(count: usize) -> String {
    format!("module app.main;\npermit {{ fs.read, process.stdout.write }}\n@id(\"main\")\nfn main() -> i64\n    uses {{ fs.read, process.stdout.write }}\n{{\n    let name = \"data.txt\";\n    let path = string_as_str(name);\n    let mut total = 0;\n    let mut newest = \"\";\n    for i in 0..{count} {{\n        newest = file_read_text(path);\n        total = total + string_len(newest);\n        0\n    }}\n    let view = string_as_str(newest);\n    let bytes = str_as_bytes(view);\n    println(string_from_i64(total + i64_from_usize(byte_len(bytes)) - string_len(newest)));\n    0\n}}\n")
}

#[test]
fn a_file_text_holds_one_mebibyte_on_every_engine() {
    const MIB: usize = 1_048_576;
    for (count, length, total) in [
        (1, MIB, Some(MIB)),
        (1, MIB + 1, None),
        // The operation count is the only bound over all reads.
        (64, 65_536, Some(64 * 65_536)),
        (65, 1, None),
        (20, MIB, Some(20 * MIB)),
    ] {
        let context = format!("{count} reads of {length}");
        #[cfg(unix)]
        for out in read(&reads(count), &[], length) {
            let stderr = String::from_utf8_lossy(&out.stderr);
            if let Some(total) = total {
                assert_eq!(out.status.code(), Some(0), "{context}: {stderr}");
                assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{total}\n"));
            } else {
                assert_eq!(out.status.code(), Some(1), "{context}");
                assert!(out.stdout.is_empty(), "{context}");
                assert!(stderr.contains("filesystem.v1"), "{context}: {stderr}");
                assert!(
                    stderr.contains("\"code\":4") || stderr.contains("/4"),
                    "{context}: {stderr}"
                );
            }
        }
        // The Web packages ask their embedder, which has no output here.
        let source = reads(count)
            .replace("fs.read, process.stdout.write", "fs.read")
            .replace("    println(string_from_i64(", "    (")
            .replace("string_len(newest)));\n    0\n", "string_len(newest))\n");
        if !command_available("node") {
            continue;
        }
        let answer = total.map_or("semaprax.filesystem.v1/4".to_owned(), |total| {
            total.to_string()
        });
        let provider = format!("{{ fileReadText: {{ read(path, maximum) {{ if (maximum !== {MIB}) throw Error(String(maximum)); return {{ ok: true, bytes: new Uint8Array({length}).fill(120) }}; }} }} }}");
        assert_eq!(
            web(&source, &format!("await call({provider});")),
            format!("{answer}\n"),
            "{context}"
        );
        assert_eq!(
            toolkit(&source, &provider),
            format!("{answer}\n"),
            "{context}"
        );
    }
}

/// The same program as a `text-toolkit-v1` module.
fn toolkit(source: &str, provider: &str) -> String {
    use wasm::internal_strings::{emit_text_toolkit_module, InternalStringOptions};
    let program = semaprax::parse(source, Path::new("texts.spx")).unwrap();
    let module = emit_text_toolkit_module(
        &program,
        &["main".to_owned()],
        InternalStringOptions::default(),
    )
    .unwrap();
    let dir = TempDir::new("long-texts-toolkit");
    std::fs::write(dir.join("app.wasm"), module.wasm_bytes()).unwrap();
    std::fs::write(dir.join("runtime.mjs"), module.runtime_source()).unwrap();
    std::fs::write(
        dir.join("probe.mjs"),
        format!("import {{ readFile }} from \"node:fs/promises\";\nconst {{ instantiate }} = await import(\"./runtime.mjs\");\nconst api = await instantiate(new Uint8Array(await readFile(\"./app.wasm\")), {provider});\nconst found = api.call(\"main\");\nconsole.log(found.kind === \"success\" ? String(found.value) : `${{found.domain}}/${{found.code}}`);\n"),
    )
    .unwrap();
    let out = Command::new("node")
        .current_dir(&dir)
        .arg("probe.mjs")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}\n{source}");
    String::from_utf8(out.stdout).unwrap()
}

/// A list of more than 8,192 items has the status of the other engines.
#[test]
fn a_web_package_names_the_list_limit() {
    if !command_available("node") {
        return;
    }
    let source = r#"module app.main;

@id("app.row")
fn row(size: i64, items: List<i64>) -> List<i64>
{
    if size == 0 { items } else { row(size - 1, list_cons(size, items)) }
}

@id("app.rows")
fn rows(count: i64, items: List<i64>) -> List<i64>
{
    if count == 0 { items } else { rows(count - 1, row(128, items)) }
}

@id("app.main")
fn main() -> i64
{
    let items = rows(65, list_nil());
    0
}
"#;
    assert_eq!(web(source, "await call();"), "semaprax.runtime.v1/2\n");
}
