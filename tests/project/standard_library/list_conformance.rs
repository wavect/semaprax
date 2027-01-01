//! Exercise the joined program route, including the shipped browser runtime.
use crate::standalone_cli::{cli, stderr, stdout};
use crate::temp_dir::TempDir;
use std::fs;
use std::process::Command;

#[test]
fn list_executes_on_all_three_backends() {
    run_conformance();
}

pub(super) fn run_conformance() {
    let source = super::super::root().join("std/list");
    for tests in [false, true] {
        let dir = TempDir::new("list-conformance");
        fs::create_dir(dir.join("src")).unwrap();
        for file in ["list.spx", "examples.spx", "tests.spx"] {
            fs::copy(source.join("src").join(file), dir.join("src").join(file)).unwrap();
        }
        let mut manifest = fs::read_to_string(source.join("semaprax.toml")).unwrap();
        if tests {
            // Exchange the entry and test roles so the selected main is exported.
            manifest = manifest
                .replace("std.list.examples", "ENTRY")
                .replace("std.list.tests", "std.list.examples")
                .replace("ENTRY", "std.list.tests");
        }
        fs::write(dir.join("semaprax.toml"), manifest).unwrap();
        for args in [&["run", "."][..], &["run", ".", "--native"]] {
            let result = cli(&dir, args);
            assert!(result.status.success(), "{}", stderr(&result));
            assert_eq!(stdout(&result), "0\n");
        }
        let build = cli(&dir, &["build", ".", "--target", "web", "-o", "site"]);
        assert!(build.status.success(), "{}", stderr(&build));
        fs::write(
            dir.join("probe.mjs"),
            r#"
import {readFileSync} from "node:fs";
import {instantiateBytes} from "./site/semaprax.js";
const {instance} = await instantiateBytes(readFileSync("site/app.wasm"));
for (let i=0; i<2; ++i) console.log(String(instance.exports.semaprax_main()));
"#,
        )
        .unwrap();
        let result = Command::new("node")
            .current_dir(&*dir)
            .arg("probe.mjs")
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", stderr(&result));
        assert_eq!(stdout(&result), "0\n0\n");
    }
}

#[test]
fn list_fold_until_refuses_invalid_handler_and_preserves_failure() {
    let source = super::super::root().join("std/list");
    let dir = TempDir::new("list-fold-until-failure");
    fs::create_dir(dir.join("src")).unwrap();
    for file in ["list.spx", "examples.spx", "tests.spx"] {
        fs::copy(source.join("src").join(file), dir.join("src").join(file)).unwrap();
    }
    let manifest = fs::read_to_string(source.join("semaprax.toml"))
        .unwrap()
        .replace("std.list.examples", "ENTRY")
        .replace("std.list.tests", "std.list.examples")
        .replace("ENTRY", "std.list.tests");
    fs::write(dir.join("semaprax.toml"), manifest).unwrap();
    let tests_path = dir.join("src/tests.spx");
    let tests = fs::read_to_string(&tests_path).unwrap();
    let invalid = tests.replace(
        "0, checked_digit, stop_at_one",
        "0, never_stop, stop_at_one",
    );
    fs::write(&tests_path, invalid).unwrap();
    let checked = cli(&dir, &["check", "."]);
    assert!(!checked.status.success());
    assert!(
        stderr(&checked).contains("SPX-T205"),
        "{}",
        stderr(&checked)
    );

    // Visiting the third element fails inside step while the owned input remains live.
    let failing = tests.replace(
        "fold_until(range(1, 4), 0, checked_digit, stop_at_one)",
        "fold_until(range(1, 4), 0, checked_digit, never_stop)",
    );
    fs::write(tests_path, failing).unwrap();
    let result = cli(&dir, &["run", ".", "--json"]);
    assert!(!result.status.success());
    let report: serde_json::Value = serde_json::from_str(&stdout(&result)).unwrap();
    assert_eq!(report["payload"]["outcome"]["kind"], "failed");
    assert_eq!(
        report["payload"]["outcome"]["status"]["domain_id"],
        "semaprax.arithmetic.v1"
    );
    assert_eq!(report["payload"]["outcome"]["status"]["code"], 4);
    let native = cli(&dir, &["run", ".", "--native"]);
    assert!(!native.status.success());
    assert!(
        stderr(&native).contains("invalid division"),
        "{}",
        stderr(&native)
    );
    let build = cli(&dir, &["build", ".", "--target", "web", "-o", "site"]);
    assert!(build.status.success(), "{}", stderr(&build));
    fs::write(
        dir.join("probe.mjs"),
        r#"
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {instantiateBytes, semanticStatus} from "./site/semaprax.js";
const {instance} = await instantiateBytes(readFileSync("site/app.wasm"));
for (let i=0; i<2; ++i) {
    assert.throws(() => instance.exports.semaprax_main(), error => {
        const status = semanticStatus(error);
        return status?.domain_id === "semaprax.arithmetic.v1" && status.code === 4;
    });
}
"#,
    )
    .unwrap();
    let result = Command::new("node")
        .current_dir(&*dir)
        .arg("probe.mjs")
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", stderr(&result));
}
