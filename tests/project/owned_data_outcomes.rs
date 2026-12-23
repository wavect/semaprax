//! The npm and web packages of an `owned-data-api.v1` Project whose private
//! functions take and return `Option` and `Result` run under Node.

use crate::cli_fixture::{replace_exactly_once, Fixture};
use crate::copy_payloads::{ITEMS, ITEMS_MAIN};
use crate::scalar_outcomes::{project_with_tests, MAIN, PARTS, TESTS};
use crate::standalone_cli::{stderr, stdout};
use crate::variant_members::{SHAPES, SHAPES_MAIN};
use semaprax::project;
use std::fs;
use std::process::Command;

const EXPORTS: &str = "\"shop.asked\", \"shop.label\", \"shop.split\", \"shop.total\"";

/// An owned result that depends on an outcome of another module.
const LABEL: &str = r#"@id("shop.label")
fn label(value: i64, input: borrow Slice<u8>, other: borrow str) -> Bytes
{
    let rest = match half(value) {
        Option::Some { value: part } => part,
        Option::None {} => 0 - 1,
    };
    if rest < 0 { bytes_copy(str_as_bytes(other)) } else { bytes_copy(input) }
}

@id("shop.main")
"#;

const PRELUDE: &str = r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { instantiate } from "./semaprax.bindings.js";
const runtime = await instantiate(new Uint8Array(await readFile("./app.wasm")));
const same = (id, args, value) => {
  assert.deepEqual(runtime.call(id, ...args), value);
  assert.deepEqual(runtime.functions[id](...args), value);
};
"#;

const CALLS: &str = r#"const bytes = Uint8Array.of(7, 8);
for (let round = 0; round < 3; round += 1) {
  same("shop.split", [8n], 204n);
  same("shop.split", [6n], -97n);
  same("shop.split", [5n], -1n);
  same("shop.total", [3n, 4n], 14n);
  same("shop.total", [0n, 4n], -1n);
  same("shop.total", [3n, 0n], -2n);
  same("shop.asked", [1n], 3n);
  same("shop.asked", [2n], 6n);
  same("shop.asked", [3n], 1n);
  same("shop.label", [4n, bytes, "odd"], bytes);
  same("shop.label", [3n, bytes, "odd"], Uint8Array.of(111, 100, 100));
}
"#;

pub(crate) fn owned_data_project(label: &str, sources: [&str; 3], exports: &str) -> Fixture {
    let [parts, main, tests] = sources;
    let fixture = project_with_tests(label, parts, main, tests, exports);
    let path = fixture.root.join("semaprax.toml");
    let manifest = replace_exactly_once(
        &fs::read_to_string(&path).unwrap(),
        "schema = \"semaprax.project.v1\"\nname = \"shop\"\n",
        "schema = \"semaprax.project.v8\"\nname = \"shop\"\nversion = \"1.0.0\"\nprofile = \"owned-data-api.v1\"\n",
    );
    fs::write(path, manifest).unwrap();
    fixture
}

/// The interpreter, and both published packages, whose calls `script` checks.
fn published(fixture: &Fixture, returned: &str, script: &str) {
    for command in ["check", "run", "test"] {
        let output = crate::cli_fixture::cli(fixture.root.path(), &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), returned);
        }
    }
    let manifest = fixture.root.join("semaprax.toml");
    let (npm, web) = (fixture.root.join("npm"), fixture.root.join("web"));
    project::with_authenticated_project(&manifest, |snapshot| {
        crate::owned_npm_publication::publish(snapshot, &manifest, &npm, false)?;
        #[cfg(not(windows))]
        snapshot.build_web(&web)?;
        Ok(())
    })
    .unwrap();
    for package in [npm, web] {
        if cfg!(windows) && !package.exists() {
            continue;
        }
        fs::write(package.join("verify.mjs"), format!("{PRELUDE}{script}")).unwrap();
        let node = Command::new("node")
            .arg("verify.mjs")
            .current_dir(&package)
            .output()
            .unwrap();
        assert!(node.status.success(), "{package:?}: {}", stderr(&node));
    }
}

#[test]
fn published_packages_run_private_outcomes_under_node() {
    let main = replace_exactly_once(MAIN, "@id(\"shop.main\")\n", LABEL);
    let fixture = owned_data_project("owned-data-outcomes", [PARTS, &main, TESTS], EXPORTS);
    published(&fixture, "20414008", CALLS);
}

const ITEMS_TESTS: &str = r#"module shop.tests;
use function @id("shop.cost") from shop.parts as cost;
use function @id("shop.make") from shop.parts as make;

@id("shop.tests.main")
fn main() -> i64
{
    cost(make(1, 1)) - 100
}
"#;

/// The test module names no type of the record that its imports take and return.
#[test]
fn published_packages_pass_records_of_outcomes_between_modules() {
    let sources = [ITEMS, ITEMS_MAIN, ITEMS_TESTS];
    let fixture = owned_data_project("owned-data-items", sources, "\"shop.priced\"");
    let calls = r#"same("shop.priced", [8n, 2n], 10071002n);
same("shop.priced", [1n, 0n], 2020202n);
same("shop.priced", [1n, 1n], 1010102n);
"#;
    published(&fixture, "12091204", calls);
}

const SHAPES_TESTS: &str = r#"module shop.tests;
use function @id("shop.half") from shop.parts as half;

@id("shop.tests.main")
fn main() -> i64
{
    half(9) - 4
}
"#;

/// A record holds a declared variant with a payload, also across modules.
#[test]
fn published_packages_run_records_of_declared_variants() {
    let sources = [SHAPES, SHAPES_MAIN, SHAPES_TESTS];
    let exports = "\"shop.half\", \"shop.sized\"";
    let fixture = owned_data_project("owned-data-shapes", sources, exports);
    let calls = r#"same("shop.sized", [0n, 1n], 5000021n);
same("shop.sized", [1n, 6n], 60023n);
same("shop.sized", [2n, 3n], 301021n);
same("shop.sized", [2n, 8n], 809024n);
same("shop.half", [9n], 4n);
"#;
    published(&fixture, "7547139", calls);
}

/// The scalar web boundary refuses such a program when it is checked.
#[test]
fn a_scalar_export_that_reaches_a_declared_variant_is_refused_by_check() {
    let sources = (SHAPES, SHAPES_MAIN, SHAPES_TESTS);
    let exports = "\"shop.half\", \"shop.sized\"";
    let fixture = project_with_tests("scalar-shapes", sources.0, sources.1, sources.2, exports);
    let checked = crate::cli_fixture::cli(fixture.root.path(), &["check"]);
    assert!(!checked.status.success());
    let report = stderr(&checked);
    assert!(
        report.contains("SPX-W115") && report.contains("shop.shape"),
        "{report}"
    );
}
