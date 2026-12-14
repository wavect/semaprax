//! Legacy Web publication must not succeed with missing String imports.
//! Execution scope is recorded in the standalone String Web package contract.

use crate::legacy_web::{assert_cli_rejected, assert_inventory, assert_rejected, temporary};
use std::fs;
use std::path::Path;

use semaprax::{hir, wasm};

const DIRECT: &str = r#"module web.direct;
@id("app.main") fn main() -> i64 { string_len("literal") }
"#;
const INSTANCE_ONLY: &str = r#"module web.instance;
@id("app.helper") fn helper<T>(value: T) -> T { let text = "instance-only"; value }
@id("app.main") fn main() -> i64 { helper<i64>(42) }
"#;

fn remove_file(path: &Path) {
    let metadata = fs::symlink_metadata(path).unwrap();
    assert!(metadata.is_file() && !metadata.file_type().is_symlink());
    fs::remove_file(path).unwrap();
}

#[test]
fn direct_and_materialized_strings_reject_before_legacy_output_effects() {
    for source in [DIRECT, INSTANCE_ONLY] {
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
        let existing = root.join("existing");
        assert_rejected(&program, &root, "SPX-W116");
        let input = root.join("input.spx");
        fs::write(&input, &canonical).unwrap();
        assert_cli_rejected(
            &input,
            &root,
            "SPX-W116",
            &["--profile internal-strings-v1", "admitted scalar exports"],
        );
        assert_inventory(&root, &["existing", "input.spx"]);
        remove_file(&input);
        remove_file(&existing.join("sentinel"));
        fs::remove_dir(&existing).unwrap();
        fs::remove_dir(&root).unwrap();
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
