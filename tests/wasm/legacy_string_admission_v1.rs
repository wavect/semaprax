//! A default Web package of a program with Strings has every import it needs.
//! Execution scope is recorded in the standalone String Web package contract.

use crate::legacy_web::temporary;
use std::fs;
use std::process::Command;

use semaprax::{hir, wasm};

const DIRECT: &str = r#"module web.direct;
@id("app.main") fn main() -> i64 { string_len("literal") }
"#;
const INSTANCE_ONLY: &str = r#"module web.instance;
@id("app.helper") fn helper<T>(value: T) -> T { let text = "instance-only"; value }
@id("app.main") fn main() -> i64 { helper<i64>(42) }
"#;

#[test]
fn direct_and_materialized_strings_take_the_authenticated_text_lowering() {
    for (source, value) in [(DIRECT, "7"), (INSTANCE_ONLY, "42")] {
        let program = semaprax::check(source, "legacy-web.spx").unwrap();
        let canonical = semaprax::format::canonical(&program);
        let reparsed = semaprax::check(&canonical, "canonical.spx").unwrap();
        assert_eq!(
            semaprax::graph::revision(&program),
            semaprax::graph::revision(&reparsed)
        );
        let resolved = hir::resolve(&program).unwrap();
        hir::validate(&resolved).unwrap();
        if source == INSTANCE_ONLY {
            assert_eq!(resolved.functions.len(), 1);
            assert_eq!(resolved.function_instances.len(), 1);
            assert!(matches!(
                resolved.functions[0].return_type,
                hir::ResolvedType::I64
            ));
        }

        let root = temporary();
        let input = root.join("input.spx");
        fs::write(&input, &canonical).unwrap();
        let web = root.join("web");
        let build = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("build")
            .arg(&input)
            .args(["--target", "web", "-o"])
            .arg(&web)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        let bytes = fs::read(web.join("app.wasm")).unwrap();
        assert!(!bytes
            .windows(b"spx_string_new".len())
            .any(|name| name == b"spx_string_new"));
        if crate::backend_tools::command_available("node") {
            fs::write(web.join("probe.mjs"), "import {readFile} from 'node:fs/promises';\nimport {instantiateBytes} from './semaprax.js';\nconst {instance}=await instantiateBytes(await readFile('./app.wasm'));\nconsole.log(String(instance.exports.semaprax_main()));\n").unwrap();
            let run = Command::new("node")
                .arg("probe.mjs")
                .current_dir(&web)
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&run.stdout),
                format!("{value}\n"),
                "{run:?}"
            );
        }
        fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn raw_string_emission_remains_a_separate_unmodified_route() {
    let program = semaprax::check(DIRECT, "raw-string.spx").unwrap();
    let bytes = wasm::emit_module(&program).unwrap();
    let mut found = false;
    for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
        if let wasmparser::Payload::ImportSection(section) = payload.unwrap() {
            for import in section.into_imports() {
                let import = import.unwrap();
                found |= import.module == "env" && import.name == "spx_string_new";
            }
        }
    }
    assert!(found, "raw String import ABI was silently rerouted");
}
