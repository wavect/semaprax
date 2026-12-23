//! `break`, `continue`, a `return` inside a loop and a returning final arm in
//! the modules of a plain Project: every engine gives the same result.

use crate::cli_fixture::cli;
use crate::project_runtime::compile_and_run_c;
use crate::scalar_web_records::project;
use crate::standalone_cli::{stderr, stdout};
use semaprax::codegen;
use std::fs;
use std::process::Command;

/// Exits next to a record with an invariant and calls.
const APP: &str = r#"module shop.app;

@id("shop.row")
record Row {
    @id("shop.row.count")
    count: i64,
    @id("shop.row.price")
    price: i64,
}
    requires count >= 0

@id("shop.first")
fn first(limit: i64, n: i64) -> i64
{
    for i in 0..n {
        let row = Row { count: i, price: 3 };
        if row.count * row.price > limit { return row.count; }
    }
    0 - 1
}

@id("shop.odd")
fn odd(n: i64) -> i64
{
    let mut total = 0;
    for i in 0..n {
        if i % 2 == 0 { continue; }
        if i > 7 { break; }
        total += i;
    }
    total
}

@id("shop.grade")
fn grade(n: i64) -> i64
{
    match n {
        0 => { return 100; },
        1..=3 => n * 10,
        _ => { return first(n, 50); },
    }
}

@id("shop.grown")
fn grown(size: i64) -> i64
{
    let mut length = 0;
    loop {
        if length >= size { break; }
        length += 2;
    }
    length
}

@id("shop.fixed")
fn fixed() -> i64
{
    first(139, 50)
}

@id("shop.tier")
fn tier(n: i64) -> i64
{
    let mut t = n;
    if n > 5 { return first(n, 50); } else if n > 3 { t += 1; } else { return 3; }
    t * 10
}
"#;

const MAIN: &str = r#"module shop.main;
use function @id("shop.first") from shop.app as first;
use function @id("shop.odd") from shop.app as odd;
use function @id("shop.grade") from shop.app as grade;
use function @id("shop.grown") from shop.app as grown;

@id("shop.main")
fn main() -> i64
{
    let mut round = 0;
    while round < 5 {
        round += 1;
        if first(10, 50) == round { break; }
    }
    round + odd(20) * 10 + grade(0) * 1000 + grade(10) * 1000000 + grown(5) * 10000000
}
"#;

const EXPORTS: &str = "\"shop.first\", \"shop.fixed\", \"shop.grade\", \"shop.odd\", \"shop.tier\"";
const RETURNED: i64 = 64_100_164;

#[test]
fn lexical_exits_beside_records_and_calls_run_in_a_plain_project() {
    let fixture = project("project-lexical-exits", APP, MAIN, EXPORTS);
    let root = fixture.root.path();
    let source = || fs::read_to_string(root.join("src/app.spx")).unwrap();
    let canonical = source();
    for arguments in [&["check"][..], &["run"], &["test"], &["fmt", "."]] {
        let command = arguments[0];
        let output = cli(root, arguments);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), RETURNED.to_string());
        }
    }
    assert_eq!(source(), canonical);
    semaprax::project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&c, root, optimization, &RETURNED.to_string());
        }
        snapshot.build_web(&root.join("web"))?;
        Ok(())
    })
    .unwrap();
    fs::write(
        root.join("web/verify.mjs"),
        r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { instantiateBytes } from "./semaprax.bindings.js";
const runtime = await instantiateBytes(await readFile("./app.wasm"));
const calls = [["shop.first", [10n, 50n], 4n], ["shop.first", [1000n, 5n], -1n],
  ["shop.odd", [20n], 16n], ["shop.odd", [4n], 4n], ["shop.fixed", [], 47n],
  ["shop.tier", [9n], 4n], ["shop.tier", [4n], 50n], ["shop.tier", [1n], 3n],
  ["shop.grade", [0n], 100n], ["shop.grade", [2n], 20n], ["shop.grade", [10n], 4n]];
for (const [name, values, value] of calls) {
  assert.deepEqual(runtime.call(name, ...values), {ok:true,value});
}
"#,
    )
    .unwrap();
    let node = Command::new("node")
        .arg("verify.mjs")
        .current_dir(root.join("web"))
        .output()
        .unwrap();
    assert!(node.status.success(), "{}", stderr(&node));
}

const TEXT_APP: &str = r#"module shop.app;

@id("shop.grown")
fn grown(size: i64) -> i64
{
    let mut text = "";
    loop {
        if string_len(text) >= size { break; }
        text += "ab";
    }
    string_len(text)
}

@id("shop.fixed")
fn fixed() -> i64
{
    47
}
"#;

const TEXT_MAIN: &str = r#"module shop.main;
use function @id("shop.grown") from shop.app as grown;

@id("shop.main")
fn main() -> i64
{
    let mut total = 0;
    for size in 0..9 {
        let length = grown(size);
        if length > 6 { return total * 10 + length; }
        total += length;
    }
    0
}
"#;

/// The exits release the text that is still owned: 0 + 2 + 2 + 4 + 4 + 6 + 6
/// is 24, then size 7 leaves with a text of eight bytes.
#[test]
fn lexical_exits_beside_owned_text_run_in_a_plain_project() {
    let fixture = project(
        "project-lexical-text",
        TEXT_APP,
        TEXT_MAIN,
        "\"shop.fixed\"",
    );
    let root = fixture.root.path();
    for command in ["check", "run"] {
        let output = cli(root, &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), "248");
        }
    }
    semaprax::project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        compile_and_run_c(&c, root, "-O2", "248");
        Ok(())
    })
    .unwrap();
}

/// The exits are admitted, not their checks: a wrong one is still refused.
#[test]
fn a_wrong_lexical_exit_in_a_project_module_is_refused() {
    for (label, from, to, code) in [
        (
            "outside",
            "    0 - 1\n",
            "    if n > 7 { break; }\n    0 - 1\n",
            "SPX-T313",
        ),
        ("type", "return row.count;", "return true;", "SPX-T103"),
    ] {
        let fixture = project("project-lexical-refused", APP, MAIN, EXPORTS);
        let path = fixture.root.join("src/app.spx");
        let current = fs::read_to_string(&path).unwrap();
        let changed = crate::cli_fixture::replace_exactly_once(&current, from, to);
        fs::write(&path, changed).unwrap();
        let checked = cli(fixture.root.path(), &["check"]);
        assert!(!checked.status.success(), "{label}");
        let report = stderr(&checked);
        assert!(report.contains(code), "{label}: {report}");
        assert!(!report.contains("SPX-G410"), "{label}: {report}");
    }
}
