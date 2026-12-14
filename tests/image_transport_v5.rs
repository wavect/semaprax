//! Semantic-image v5 transport regressions.
//!
//! One harness binary for the whole v5 transport surface. Each module below
//! was its own integration test binary, and every one statically linked the
//! compiler, so the family cost nineteen executables to express one subject.
//! The modules stay independent: each owns a distinct fixture root and
//! asserts only over its own session.
//!
//! `mod` in a test crate root resolves against `tests/`, so each module names
//! its file explicitly.

use image_rpc::{bound, payload};
use semaprax::image_transport::VNextSession;
use semaprax::project::ProjectCandidate;
use serde_json::{json, Value};

#[path = "support/image_project.rs"]
mod image_project;
#[path = "support/image_rpc.rs"]
mod image_rpc;
#[path = "support/temp_dir.rs"]
mod temp_dir;

#[path = "image_transport_v5/analysis_artifact_evidence.rs"]
mod analysis_artifact_evidence;
#[path = "image_transport_v5/analysis_boundary_attachments.rs"]
mod analysis_boundary_attachments;
#[path = "image_transport_v5/artifact_delta.rs"]
mod artifact_delta;
#[path = "image_transport_v5/builtin_calls.rs"]
mod builtin_calls;
#[path = "image_transport_v5/c_artifacts.rs"]
mod c_artifacts;
#[path = "image_transport_v5/cleanup_dependencies.rs"]
mod cleanup_dependencies;
#[path = "image_transport_v5/contract_delta.rs"]
mod contract_delta;
#[path = "image_transport_v5/contract_holes.rs"]
mod contract_holes;
#[path = "image_transport_v5/declaration_dependencies.rs"]
mod declaration_dependencies;
#[path = "image_transport_v5/dependency_navigation.rs"]
mod dependency_navigation;
#[path = "image_transport_v5/deployment_contract_evidence.rs"]
mod deployment_contract_evidence;
#[path = "image_transport_v5/draft_archive.rs"]
mod draft_archive;
#[path = "image_transport_v5/draft_merge.rs"]
mod draft_merge;
#[path = "image_transport_v5/draft_rebase.rs"]
mod draft_rebase;
#[path = "image_transport_v5/draft_recovery.rs"]
mod draft_recovery;
#[path = "image_transport_v5/explorer.rs"]
mod explorer;
#[path = "image_transport_v5/field_place.rs"]
mod field_place;
#[path = "image_transport_v5/function_reference.rs"]
mod function_reference;
#[path = "image_transport_v5/nominal_rename.rs"]
mod nominal_rename;
#[path = "image_transport_v5/openapi_artifacts.rs"]
mod openapi_artifacts;
#[path = "image_transport_v5/ownership_delta.rs"]
mod ownership_delta;
#[path = "image_transport_v5/test_tasks.rs"]
mod test_tasks;
#[path = "image_transport_v5/workspace.rs"]
mod workspace;

impl image_project::ProjectFixture {
    fn build_session(
        &self,
        candidate_prepare: bool,
        build_enabled: bool,
    ) -> semaprax::image_transport::VNextSession {
        self.vnext_session(semaprax::image_transport::VNextPolicy {
            candidate_prepare,
            build_enabled,
            ..Default::default()
        })
    }
}

fn selected_expression(
    candidate: &ProjectCandidate,
    target: &str,
    contract: bool,
    snippet: &str,
) -> String {
    let text = if contract {
        candidate.contract_expression_catalog(target)
    } else {
        candidate.expression_catalog(target)
    }
    .unwrap();
    let catalog: Value = serde_json::from_str(&text).unwrap();
    let source = candidate
        .revision()
        .sources()
        .iter()
        .find(|source| source.path() == "src/core.spx")
        .unwrap()
        .source();
    let rows: Vec<_> = catalog["expressions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            let span = &row["source_span"];
            row["replaceable"] == true
                && source.get(
                    span["start"].as_u64().unwrap() as usize
                        ..span["end"].as_u64().unwrap() as usize,
                ) == Some(snippet)
        })
        .collect();
    assert_eq!(rows.len(), 1);
    rows[0]["expression_id"].as_str().unwrap().to_owned()
}

fn hole_context(session: &mut VNextSession, draft: &str, hole: &str) -> Value {
    payload(bound(
        session,
        "hole/query",
        json!({"draft_revision":draft,"hole_id":hole}),
    ))
}

fn calculator_draft(session: &mut VNextSession) -> Value {
    let candidate = payload(bound(session, "candidate/open", json!({})));
    let first = payload(bound(
        session,
        "hole/open",
        json!({"candidate_revision":candidate["candidate_revision"],"target":"calculator.add","hole_id":"add"}),
    ));
    payload(bound(
        session,
        "hole/open",
        json!({"candidate_revision":candidate["candidate_revision"],"draft_revision":first["draft_revision"],"target":"calculator.subtract","hole_id":"subtract"}),
    ))
}
