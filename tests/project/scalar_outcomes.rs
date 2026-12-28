//! `Option` and `Result` of Copy scalars in a scalar Project, and a scalar
//! `match` in a web program without records: the interpreter, native C and Core
//! Wasm agree, also across modules.

use crate::cli_fixture::{replace_exactly_once, Fixture};
use crate::project_runtime::{compile_and_run_c, run_internal_wasm};
use crate::standalone_cli::{stderr, stdout};
use semaprax::{codegen, project, wasm};
use std::fs;
use std::process::Command;

pub(crate) const PARTS: &str = r#"module shop.parts;

@id("shop.half")
fn half(value: i64) -> Option<i64>
{
    if value % 2 == 0 { Option<i64>::Some { value: value / 2 } } else { Option<i64>::None {} }
}

@id("shop.quarter")
fn quarter(value: i64) -> Option<i64>
{
    let first = half(value)?;
    half(first)
}

@id("shop.priced")
fn priced(price: i64, sold_out: bool) -> Result<i64, bool>
{
    if price < 1 { Result<i64, bool>::Err { error: sold_out } } else { Result<i64, bool>::Ok { value: price * 2 } }
}

@id("shop.known")
fn known(flag: Option<bool>, seen: Result<bool, i64>) -> i64
{
    let first = match flag {
        Option::Some { value } => if value { 1 } else { 2 },
        Option::None {} => 3,
    };
    match seen {
        Result::Ok { value } => if value { first } else { 0 - first },
        Result::Err { error } => first * error,
    }
}
"#;

pub(crate) const MAIN: &str = r#"module shop.main;
use function @id("shop.half") from shop.parts as half;
use function @id("shop.known") from shop.parts as known;
use function @id("shop.priced") from shop.parts as priced;
use function @id("shop.quarter") from shop.parts as quarter;

@id("shop.sum")
fn sum(left: i64, right: i64) -> Result<i64, bool>
{
    let one = priced(left, left == 0)?;
    let two = priced(right, false)?;
    Result<i64, bool>::Ok { value: one + two }
}

@id("shop.split")
fn split(value: i64) -> i64
{
    let whole = match quarter(value) {
        Option::Some { value: part } => part,
        Option::None {} => 0 - 1,
    };
    if let Option::Some { value: rest } = half(value) { whole * 100 + rest } else { whole }
}

@id("shop.total")
fn total(left: i64, right: i64) -> i64
{
    match sum(left, right) {
        Result::Ok { value } => value,
        Result::Err { error } => if error { 0 - 1 } else { 0 - 2 },
    }
}

@id("shop.asked")
fn asked(code: i64) -> i64
{
    let flag = if code > 2 { Option<bool>::Some { value: code == 3 } } else { Option<bool>::None {} };
    let seen = if code % 2 == 0 { Result<bool, i64>::Err { error: code } } else { Result<bool, i64>::Ok { value: code < 4 } };
    known(flag, seen)
}

@id("shop.main")
fn main() -> i64
{
    split(8) * 100000 + total(3, 4) * 1000 + asked(4)
}
"#;

pub(crate) const TESTS: &str = r#"module shop.tests;
use function @id("shop.quarter") from shop.parts as quarter;

@id("shop.tests.main")
fn main() -> i64
{
    match quarter(12) { Option::Some { value } => value - 3, Option::None {} => 1, }
}
"#;

/// 8 halves to 4 and 2, twice 3 plus twice 4 is 14, and a false flag times 4.
const RETURNED: i64 = 20_414_008;

fn project(label: &str, parts: &str, main: &str, exports: &str) -> Fixture {
    project_with_tests(label, parts, main, TESTS, exports)
}

pub(crate) fn project_with_tests(
    label: &str,
    parts: &str,
    main: &str,
    tests: &str,
    exports: &str,
) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    let manifest = format!("schema = \"semaprax.project.v1\"\nname = \"shop\"\nentry = \"shop.main\"\nsources = [\"src/main.spx\", \"src/parts.spx\", \"src/tests.spx\"]\nweb_exports = [{exports}]\ntests = [\"shop.tests\"]\n");
    fs::write(fixture.root.join("semaprax.toml"), manifest).unwrap();
    for (file, source) in [
        ("main.spx", main),
        ("parts.spx", parts),
        ("tests.spx", tests),
    ] {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    fixture
}

/// The interpreter, C at two levels, internal Core Wasm and the web package,
/// whose calls `script` checks.
pub(crate) fn on_every_engine(fixture: &Fixture, returned: i64, script: &str) {
    let root = fixture.root.path();
    for command in ["check", "run", "test"] {
        let output = crate::cli_fixture::cli(root, &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), returned.to_string());
        }
    }
    let web = fixture.root.join("web");
    project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&c, root, optimization, &returned.to_string());
        }
        let entry = wasm::emit_resolved_module(snapshot.entry_program());
        run_internal_wasm(&entry.map_err(|error| vec![error])?, root, returned);
        snapshot.build_web(&web)?;
        Ok(())
    })
    .unwrap();
    let harness = format!(
        r#"import assert from "node:assert/strict";
import {{ readFile }} from "node:fs/promises";
import {{ instantiateBytes }} from "./semaprax.bindings.js";
const runtime = await instantiateBytes(await readFile("./app.wasm"));
const same = (id, args, value) => assert.deepEqual(runtime.call(id, ...args), {{ok:true,value}});
{script}"#
    );
    fs::write(web.join("verify.mjs"), harness).unwrap();
    let node = Command::new("node")
        .arg("verify.mjs")
        .current_dir(&web)
        .output()
        .unwrap();
    assert!(node.status.success(), "{}", stderr(&node));
}

const EXPORTS: &str = "\"shop.asked\", \"shop.main\", \"shop.split\", \"shop.total\"";

const CALLS: &str = r#"same("shop.main", [], 20414008n);
same("shop.split", [8n], 204n);
same("shop.split", [6n], -97n);
same("shop.split", [5n], -1n);
same("shop.total", [3n, 4n], 14n);
same("shop.total", [0n, 4n], -1n);
same("shop.total", [3n, 0n], -2n);
same("shop.asked", [1n], 3n);
same("shop.asked", [2n], 6n);
same("shop.asked", [3n], 1n);
same("shop.asked", [5n], -2n);
"#;

#[test]
fn outcomes_cross_modules_on_every_engine() {
    let fixture = project("scalar-outcomes", PARTS, MAIN, EXPORTS);
    on_every_engine(&fixture, RETURNED, CALLS);
}

/// The same program with a record uses the other web admission path.
#[test]
fn outcomes_beside_a_record_run_on_every_engine() {
    let main = replace_exactly_once(
        MAIN,
        "@id(\"shop.sum\")\n",
        "@id(\"shop.pair\")\nrecord Pair {\n    @id(\"shop.pair.left\")\n    left: i64,\n    @id(\"shop.pair.right\")\n    right: i64,\n}\n\n@id(\"shop.sum\")\n",
    );
    let main = replace_exactly_once(
        &main,
        "    match sum(left, right) {",
        "    let pair = Pair { left: left, right: right };\n    match sum(pair.left, pair.right) {",
    );
    let fixture = project("scalar-outcomes-record", PARTS, &main, EXPORTS);
    on_every_engine(&fixture, RETURNED, CALLS);
}

const GRADES: &str = r#"module shop.main;

@id("shop.graded")
fn graded(count: i64, express: bool) -> i64
{
    let base = match count {
        0 => 0 - 1,
        1 | 2 => 10,
        many if many > 50 => many,
        _ => count * 3,
    };
    match express {
        true => base + 1000,
        _ => base,
    }
}

@id("shop.lettered")
fn lettered(letter: char, small: i32) -> i64
{
    let first = match letter {
        'a' | 'b' => 1,
        _ => 2,
    };
    match small {
        7i32 => first * 10,
        _ => first,
    }
}

@id("shop.first")
fn first(limit: i64) -> i64
{
    let mut at = 0;
    while at < limit {
        let step = match at {
            4 => 100,
            _ => 1,
        };
        at = at + step;
    }
    at
}

@id("shop.main")
fn main() -> i64
{
    graded(2, false) * 1000 + graded(60, true) + lettered('b', 7i32)
}
"#;

#[test]
fn a_scalar_match_runs_in_a_web_program_without_records() {
    let exports = "\"shop.first\", \"shop.graded\", \"shop.lettered\", \"shop.main\"";
    let fixture = project("scalar-web-match", PARTS, GRADES, exports);
    let calls = r#"same("shop.main", [], 11070n);
same("shop.graded", [0n, false], -1n);
same("shop.graded", [1n, true], 1010n);
same("shop.graded", [50n, false], 150n);
same("shop.graded", [51n, false], 51n);
same("shop.lettered", [97, 7], 10n);
same("shop.lettered", [122, 7], 20n);
same("shop.lettered", [122, 8], 2n);
same("shop.first", [3n], 3n);
same("shop.first", [9n], 104n);
"#;
    on_every_engine(&fixture, 11_070, calls);
}

/// An owned payload crosses no function boundary, and no outcome crosses the
/// host boundary of a web export.
#[test]
fn other_outcomes_are_refused() {
    for (label, function, code) in [
        (
            "string",
            "@id(\"shop.named\")\nfn named(value: i64) -> Option<string>\n{\n    Option<string>::None {}\n}\n",
            "SPX-G174",
        ),
        (
            "nested",
            "@id(\"shop.named\")\nfn named(value: i64) -> Option<Option<i64>>\n{\n    Option<Option<i64>>::None {}\n}\n",
            "SPX-T223",
        ),
    ] {
        let parts = format!("{PARTS}\n{function}");
        let fixture = project(
            &format!("scalar-outcomes-{label}"),
            &parts,
            MAIN,
            "\"shop.main\"",
        );
        // `check` accepts the owned payload: that Project runs as one program.
        let checked = crate::cli_fixture::cli(fixture.root.path(), &["build", "--target", "npm"]);
        assert!(!checked.status.success(), "{label}");
        let report = stderr(&checked);
        assert!(report.contains(code), "{label}: {report}");
    }
    for export in ["shop.half", "shop.known"] {
        let exports = format!("\"{export}\"");
        let fixture = project("scalar-outcomes-export", PARTS, MAIN, &exports);
        let checked = crate::cli_fixture::cli(fixture.root.path(), &["check"]);
        assert!(!checked.status.success(), "{export}");
        let report = stderr(&checked);
        assert!(report.contains("SPX-W115"), "{export}: {report}");
    }
}
