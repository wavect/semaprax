//! Exercise the joined program route, including the shipped browser runtime.
use crate::standalone_cli::{cli, stderr, stdout};
use crate::temp_dir::TempDir;
use std::fs;
use std::process::Command;

#[test]
fn option_executes_on_all_three_backends() {
    run_conformance();
}

pub(super) fn run_conformance() {
    let source = super::super::root().join("std/option");
    for tests in [false, true] {
        let dir = TempDir::new("option-conformance");
        fs::create_dir(dir.join("src")).unwrap();
        for file in ["option.spx", "examples.spx", "tests.spx"] {
            fs::copy(source.join("src").join(file), dir.join("src").join(file)).unwrap();
        }
        let mut manifest = fs::read_to_string(source.join("semaprax.toml")).unwrap();
        if tests {
            // Exchange the entry and test roles so the selected main is exported.
            manifest = manifest
                .replace("std.option.examples", "ENTRY")
                .replace("std.option.tests", "std.option.examples")
                .replace("ENTRY", "std.option.tests");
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
