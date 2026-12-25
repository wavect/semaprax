//! Legacy Web publication must not succeed with imports its loader lacks.
//! The import-inventory rule is recorded in the scalar export specification.

use crate::legacy_web::assert_missing;
use crate::legacy_web::{assert_cli_rejected, assert_inventory, assert_rejected, temporary};
use std::fs;
use std::path::Path;
use std::process::Command;

use semaprax::wasm;

const ITERATOR_OPERATIONS: &str = include_str!("../../examples/iterator-operations.spx");
/// Shapes the loader has no imports for, the import each one stops at, and the
/// rewrite the help names.
const REFUSED: [(&str, &str, &str, &str); 2] = [
    (
        "box.spx",
        "module web.box;

@id(\"web.box.main\")
fn main() -> i64
{
    let value = box_new<Bytes>(bytes_zeroed(3usize));
    let inner = box_into_inner<Bytes>(value);
    i64_from_usize(byte_len(bytes_as_slice(inner)))
}
",
        "env.spx_box_new_v2 (function); a `Box<T>` that owns `Bytes` needs it",
        "instead of a `Box<T>`",
    ),
    (
        "rows.spx",
        "module web.rows;

@id(\"web.rows.row\")
record Row { a: Bytes, b: Bytes, n: i64, }

@id(\"web.rows.main\")
fn main() -> i64
{
    let data = [1u8];
    let rows = vec_with_capacity<Row>(1usize);
    let full = vec_push<Row>(rows, Row { a: bytes_copy(array_as_slice(data)), b: bytes_copy(array_as_slice(data)), n: 1 });
    i64_from_usize(vec_len<Row>(full))
}
",
        "env.spx_vec_record_push_v2 (function); a vector of records with two `Bytes` fields",
        "store the text in `string` fields",
    ),
];

fn imports(bytes: &[u8]) -> Vec<(String, String, bool)> {
    let mut found = Vec::new();
    for payload in wasmparser::Parser::new(0).parse_all(bytes) {
        if let wasmparser::Payload::ImportSection(section) = payload.unwrap() {
            for import in section.into_imports() {
                let import = import.unwrap();
                found.push((
                    import.module.to_owned(),
                    import.name.to_owned(),
                    matches!(import.ty, wasmparser::TypeRef::Func(_)),
                ));
            }
        }
    }
    found
}

#[test]
fn unsupplied_imports_reject_before_legacy_web_output_effects() {
    for (name, source, import, rewrite) in REFUSED {
        let program = semaprax::check(source, name).unwrap();
        let canonical = semaprax::format::canonical(&program);
        let reparsed = semaprax::check(&canonical, "canonical.spx").unwrap();
        assert_eq!(
            semaprax::graph::revision(&program),
            semaprax::graph::revision(&reparsed)
        );

        let root = temporary();
        let existing = root.join("existing");
        let message = assert_rejected(&program, &root, "SPX-W131");
        assert!(message.contains(import), "{name}: {message}");
        let input = root.join(name);
        fs::write(&input, source).unwrap();
        assert_cli_rejected(&input, &root, "SPX-W131", &[rewrite]);
        assert_inventory(&root, &[name, "existing"]);
        fs::remove_file(&input).unwrap();
        fs::remove_file(existing.join("sentinel")).unwrap();
        fs::remove_dir(&existing).unwrap();
        fs::remove_dir(&root).unwrap();
    }
}

#[test]
fn raw_vec_emission_remains_a_separate_unmodified_route() {
    let program = semaprax::check(ITERATOR_OPERATIONS, "raw-vec.spx").unwrap();
    let bytes = wasm::emit_module(&program).unwrap();
    assert!(
        imports(&bytes)
            .iter()
            .any(|(module, name, function)| module == "env"
                && name == "spx_vec_with_capacity"
                && *function),
        "raw Vec import ABI was silently rerouted"
    );
}

#[test]
fn scalar_calculator_still_builds_a_loadable_legacy_web_package() {
    let root = temporary();
    let output = root.join("calculator");
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator.spx");
    let result = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("build")
        .arg(&input)
        .args(["--target", "web", "-o", "calculator"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_inventory(
        &output,
        &[
            "app.wasm",
            "index.html",
            "package.json",
            "semaprax.js",
            "semaprax.manifest.json",
        ],
    );
    let bytes = fs::read(output.join("app.wasm")).unwrap();
    let observed = imports(&bytes);
    assert!(!observed.is_empty());
    assert!(observed
        .iter()
        .all(|(module, _, function)| module == "env" && *function));
    if crate::backend_tools::command_available("node") {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs");
        let result = Command::new("node")
            .arg(script)
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "node failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), "42");
    }
    for entry in fs::read_dir(&output).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    fs::remove_dir(&output).unwrap();
    fs::remove_dir(&root).unwrap();
}

#[test]
fn emission_failure_leaves_no_legacy_web_output() {
    let source = include_str!("../../examples/http_app_routing.spx");
    let program = semaprax::check(source, "http_app_routing.spx").unwrap();
    let root = temporary();
    let missing = root.join("missing");
    for _ in 0..2 {
        let error = wasm::build_web(&program, &missing).unwrap_err();
        assert_eq!(error.code, "SPX-W110");
        assert_missing(&missing);
        assert_inventory(&root, &[]);
    }
    fs::remove_dir(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn legacy_web_refuses_a_symlinked_output_parent_and_an_existing_leaf() {
    let program = semaprax::check(
        include_str!("../../examples/calculator.spx"),
        "calculator.spx",
    )
    .unwrap();
    let root = temporary();
    let real = root.join("real");
    let link = root.join("link");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let error = wasm::build_web(&program, &link.join("calculator")).unwrap_err();
    assert_eq!(error.code, "SPX-I301");
    assert!(error.message.contains("symbolic link"));
    assert_inventory(&real, &[]);
    assert_eq!(fs::read_link(&link).unwrap(), real);

    let existing = real.join("existing");
    fs::create_dir(&existing).unwrap();
    let error = wasm::build_web(&program, &existing).unwrap_err();
    assert_eq!(error.code, "SPX-I307");
    assert_inventory(&existing, &[]);
    fs::remove_dir_all(root).unwrap();
}
