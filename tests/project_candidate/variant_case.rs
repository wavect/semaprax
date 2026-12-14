//! Adding cases to owned variants.

use crate::image_project::{ProjectFixture, APP_CORE_TEST_FILES};
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{ProjectCandidate, SemanticChange};
use serde_json::{json, Value};
use std::sync::Arc;

fn new_fixture(with_pattern: bool) -> ProjectFixture {
    let body = if with_pattern {
        "let value = Choice::Empty {}; match value { Choice::Empty {} => 7, Choice::Number { value: _ } => 8, }"
    } else {
        "let value = Choice::Empty {}; 7"
    };
    let core_source = format!(
        r#"module variant.core;
@id("variant.choice") variant Choice {{
    @id("variant.choice.empty") Empty,
    @id("variant.choice.number") Number {{
        @id("variant.choice.number.value") value: i64,
    }},
}}
@id("variant.unrelated") fn unrelated() -> i64 {{ 1 }}
@id("variant.public") fn public_value() -> i64 {{ {body} }}
"#
    );

    ProjectFixture::from_sources(
        "variant-case",
        r#"schema = "semaprax.project.v8"
name = "variant-case"
version = "1.0.0"
profile = "owned-data-api.v1"
entry = "variant.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
web_exports = ["variant.public"]
tests = ["variant.tests"]
"#,
        &[
            ("src/core.spx", core_source.as_str()),
            (
                "src/app.spx",
                r#"module variant.app;
use function @id("variant.public") from variant.core as public_value;
@id("variant.main") fn main() -> i64 { public_value() }
"#,
            ),
            (
                "src/tests.spx",
                r#"module variant.tests;
use function @id("variant.public") from variant.core as public_value;
@id("variant.test") fn main() -> i64 { if public_value() == 7 { 0 } else { 1 } }
"#,
            ),
        ],
    )
}

fn request(case_id: &str, case_name: &str) -> Value {
    json!({
        "kind":"add_variant_case",
        "target":"variant.choice",
        "case":{
            "id":case_id,
            "name":case_name,
            "field":{"id":format!("{case_id}.bytes"),"name":"payload","type":"Bytes"}
        }
    })
}

fn apply(
    candidate: &ProjectCandidate,
    intent: &Value,
) -> Result<ProjectCandidate, Vec<Diagnostic>> {
    candidate.apply(
        candidate.candidate_digest(),
        &SemanticChange::new(candidate.revision().project_revision(), intent)?,
    )
}

fn core(candidate: &ProjectCandidate) -> &str {
    candidate
        .revision()
        .sources()
        .iter()
        .find(|source| source.path() == "src/core.spx")
        .unwrap()
        .source()
}

fn diagnostic<T>(result: Result<T, Vec<Diagnostic>>, code: &str) {
    match result {
        Ok(_) => panic!("expected {code}"),
        Err(errors) => assert!(errors.iter().any(|error| error.code == code), "{errors:?}"),
    }
}

#[test]
fn appends_one_owned_bytes_case_without_rewriting_existing_constructors() {
    let fixture = new_fixture(false);
    let disk = fixture.named_file_bytes(&APP_CORE_TEST_FILES);
    let root = fixture.open_candidate();
    let change = SemanticChange::new(
        root.revision().project_revision(),
        &request("variant.choice.data", "Data"),
    )
    .unwrap();
    let candidate = root.apply(root.candidate_digest(), &change).unwrap();
    let source = core(&candidate);
    // Canonical formatting puts an `@id` attribute on its own line.
    assert!(source.contains("@id(\"variant.choice.data\")\n    Data {"));
    assert!(source.contains("@id(\"variant.choice.data.bytes\")\n        payload: Bytes,"));
    assert_eq!(source.matches("Choice::Empty {}").count(), 1);
    assert!(!source.contains("Choice::Data"));
    let graph: Value = serde_json::from_str(candidate.revision().semantic_graph()).unwrap();
    assert!(graph["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| {
            entry["id"] == "variant.choice.data"
                && entry["kind"] == "variant_case"
                && entry["owner"] == "variant.choice"
        }));
    assert!(graph["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| {
            entry["id"] == "variant.choice.data.bytes"
                && entry["kind"] == "case_field"
                && entry["owner"] == "variant.choice.data"
        }));
    let replay = ProjectCandidate::replay(
        Arc::clone(root.base_revision()),
        root.base_revision().project_revision(),
        &[change],
        candidate.to_json().as_bytes(),
    )
    .unwrap();
    assert_eq!(replay.to_json(), candidate.to_json());
    candidate
        .revision()
        .execute_entry(&Default::default())
        .unwrap();
    semaprax::codegen::emit_hir_c(candidate.revision().entry_program()).unwrap();
    semaprax::wasm::emit_resolved_module(candidate.revision().entry_program()).unwrap();
    assert_eq!(fixture.named_file_bytes(&APP_CORE_TEST_FILES), disk);
}

#[test]
fn rejects_patterns_string_payloads_and_identity_collisions_atomically() {
    let patterned = new_fixture(true);
    let patterned_root = patterned.open_candidate();
    diagnostic(
        apply(&patterned_root, &request("variant.choice.data", "Data")),
        "SPX-G516",
    );

    let fixture = new_fixture(false);
    let disk = fixture.named_file_bytes(&APP_CORE_TEST_FILES);
    let root = fixture.open_candidate();
    let mut string = request("variant.choice.data", "Data");
    string["case"]["field"]["type"] = json!("string");
    diagnostic(apply(&root, &string), "SPX-G516");
    diagnostic(
        apply(&root, &request("variant.choice.empty", "Different")),
        "SPX-G516",
    );
    assert_eq!(fixture.named_file_bytes(&APP_CORE_TEST_FILES), disk);
}

#[test]
fn merge_replays_after_unrelated_change_and_rejects_competing_case_additions() {
    let fixture = new_fixture(false);
    let root = fixture.open_candidate();
    let left = apply(&root, &request("variant.choice.data", "Data")).unwrap();
    let right = apply(
        &root,
        &json!({"kind":"rename_declaration","target":"variant.unrelated","name":"renamed"}),
    )
    .unwrap();
    let merged = left
        .merge(left.candidate_digest(), &right, right.candidate_digest())
        .unwrap();
    assert!(core(merged.candidate()).contains("fn renamed("));

    let competing = apply(&root, &request("variant.choice.other", "Other")).unwrap();
    diagnostic(
        left.merge(
            left.candidate_digest(),
            &competing,
            competing.candidate_digest(),
        ),
        "SPX-G235",
    );
}
