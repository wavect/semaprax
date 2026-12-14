//! Real standalone v8/direct-HIR v9 provider evidence, not Project activation.
//! The allocator observes only the generated C translation unit; neither a
//! successful context close nor safe Rust values establish physical freeing.
use crate::physical;
use std::fs;

#[path = "../native_owned_data_string_settlement_v1/subject.rs"]
mod subject;

fn run(sanitized: bool) {
    let root = physical::reserve("owned-data-strings");
    let probes = [(false, "probe-v8"), (true, "probe-v9")];
    for (flat, stem) in probes {
        let artifact = subject::artifact(flat);
        let descriptor: serde_json::Value = serde_json::from_slice(&artifact.descriptor).unwrap();
        assert_eq!(
            descriptor["exports"].as_array().unwrap().len(),
            artifact.selected.len()
        );
        assert!(artifact.selected.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(artifact.digest.len(), "sha256:".len() + 64);
        let source = root.join(format!("{stem}.c"));
        fs::write(
            &source,
            format!(
                "{}\n{}\n{}\n#define FIXTURE_FLAT {}\n{}",
                include_str!("../support/native_fixture_stdio.c"),
                include_str!("../native_owned_utf8_settlement_v1/allocations.c"),
                artifact.provider,
                u8::from(flat),
                include_str!("../native_owned_data_string_settlement_v1/probe.c"),
            ),
        )
        .unwrap();
        physical::run(
            &root,
            stem,
            sanitized,
            &[],
            b"standalone-sdk-strings-settled\n",
        );
    }
    physical::remove_probes(&root, &probes.map(|(_, stem)| stem));
}

#[test]
fn standalone_owned_data_strings_settle_at_o0_and_o2() {
    run(false);
}

#[test]
#[ignore = "requires explicitly provisioned Clang ASan/UBSan runtime"]
fn provisioned_owned_data_strings_asan_ubsan() {
    run(true);
}

#[test]
fn standalone_descriptor_does_not_widen_project_wasm_string_admission() {
    use semaprax::project::{self, PublicApiSubject};
    for flat in [false, true] {
        let source = if flat {
            r#"module guard.flat;
@id("record") record Payload { @id("field") bytes: Bytes, }
@id("call") fn value(input: borrow Slice<u8>) -> Payload {
    let kept = "internal"; Payload { bytes: bytes_copy(input) }
}
@id("main") fn main() -> i64 { 0 }
"#
        } else {
            r#"module guard.bytes;
@id("call") fn value(input: borrow Slice<u8>) -> Bytes {
    let kept = "internal"; bytes_copy(input)
}
@id("main") fn main() -> i64 { 0 }
"#
        };
        let program =
            semaprax::hir::resolve(&semaprax::check(source, "guard.spx").unwrap()).unwrap();
        let selected = ["call".to_owned()];
        let fact = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
        let subject = PublicApiSubject {
            project_schema: if flat {
                project::FLAT_OWNED_RECORD_PROJECT_SCHEMA
            } else {
                project::PUBLIC_OWNED_DATA_PROJECT_SCHEMA
            },
            project_revision: fact,
            workspace_revision: fact,
            project_graph_digest: fact,
        };
        let error = if flat {
            let descriptor =
                project::derive_flat_owned_record_api_descriptor(&program, &selected, subject)
                    .unwrap();
            semaprax::wasm::emit_resolved_module_with_flat_owned_record_exports(
                &program,
                &descriptor,
            )
            .unwrap_err()
        } else {
            let descriptor =
                project::derive_public_api_descriptor(&program, &selected, subject).unwrap();
            semaprax::wasm::emit_resolved_module_with_owned_data_exports(&program, &descriptor)
                .unwrap_err()
        };
        assert_eq!(error.code, "SPX-W110");
        assert_eq!(
            error.message,
            "owned string literal reached a non-v10 WebAssembly profile"
        );
        if !flat {
            // A valid v10 scalar export still needs String runtime storage for
            // the complete emitted inventory, including an unselected helper.
            // A UTF-8 result in the plan is therefore not the profile selector.
            let utf8_source = r#"module guard.utf8;
@id("call") fn value() -> i64 { 0 }
@id("text") fn text() -> string { "internal" }
@id("main") fn main() -> i64 { 0 }
"#;
            let utf8_program =
                semaprax::hir::resolve(&semaprax::check(utf8_source, "guard-utf8.spx").unwrap())
                    .unwrap();
            let utf8 = project::derive_public_api_descriptor(
                &utf8_program,
                &selected,
                PublicApiSubject {
                    project_schema: project::PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
                    project_revision: fact,
                    workspace_revision: fact,
                    project_graph_digest: fact,
                },
            )
            .unwrap();
            let bytes =
                semaprax::wasm::emit_resolved_module_with_owned_data_exports(&utf8_program, &utf8)
                    .unwrap();
            wasmparser::Validator::new().validate_all(&bytes).unwrap();
        }
    }
}

#[test]
fn nested_public_bytes_profile_does_not_select_v10_for_an_internal_string() {
    let source = r#"module guard.nested;
@id("leaf") record Leaf { @id("leaf.bytes") bytes: Bytes, }
@id("root") record Root { @id("root.leaf") leaf: Leaf, }
@id("call") fn value(input: borrow Slice<u8>) -> Root {
    let kept = "internal";
    Root { leaf: Leaf { bytes: bytes_copy(input) } }
}
@id("main") fn main() -> i64 { 0 }
"#;
    let program =
        semaprax::hir::resolve(&semaprax::check(source, "guard-nested.spx").unwrap()).unwrap();
    let fact = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
    let descriptor = semaprax::project::derive_nested_owned_record_api_descriptor(
        &program,
        &["call".to_owned()],
        semaprax::project::PublicApiSubject {
            project_schema: semaprax::project::NESTED_OWNED_RECORD_PROJECT_SCHEMA,
            project_revision: fact,
            workspace_revision: fact,
            project_graph_digest: fact,
        },
    )
    .unwrap();
    let error = semaprax::wasm::emit_resolved_module_with_nested_owned_record_exports(
        &program,
        &descriptor,
    )
    .unwrap_err();
    assert_eq!(error.code, "SPX-W110");
    assert_eq!(
        error.message,
        "owned string literal reached a non-v10 WebAssembly profile"
    );
}
