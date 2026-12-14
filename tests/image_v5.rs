//! Semantic-image v5 protocol regressions outside the transport surface.
//!
//! One harness binary for the remaining v5 image subjects: candidate reads,
//! draft and hole navigation, retained subjects, source review, and the
//! constructor families. Each module below was its own integration test
//! binary, and every one statically linked the compiler, so the family cost
//! thirteen executables to express one subject. The modules stay independent:
//! each owns a distinct fixture root and asserts only over its own session.
//!
//! `mod` in a test crate root resolves against `tests/`, so each module names
//! its file explicitly.

#[path = "support/image_project.rs"]
mod image_project;
#[path = "support/image_rpc.rs"]
mod image_rpc;
#[path = "support/temp_dir.rs"]
mod temp_dir;

use image_project::ProjectFixture;
use image_rpc::{bound, payload};
use semaprax::image_transport::VNextSession;
use semaprax::project::SemanticChange;
use semaprax::project::{ProjectCandidate, ProjectCandidateArchive};
use serde_json::{json, Value};

impl ProjectFixture {
    fn session_with_candidates(&self, candidates: &[&ProjectCandidate]) -> VNextSession {
        let mut session = self.candidate_session(true);
        for candidate in candidates {
            let archive =
                ProjectCandidateArchive::prepare(candidate, candidate.candidate_digest()).unwrap();
            session
                .restore_candidate_archive(
                    archive.to_json().as_bytes(),
                    archive.archive_digest(),
                    archive.candidate_digest(),
                )
                .unwrap();
        }
        session
    }
}

#[path = "image_v5/candidate_analysis_coverage.rs"]
mod candidate_analysis_coverage;
#[path = "image_v5/candidate_dependency_navigation.rs"]
mod candidate_dependency_navigation;
#[path = "image_v5/candidate_function_facets.rs"]
mod candidate_function_facets;
#[path = "image_v5/candidate_impact_navigation.rs"]
mod candidate_impact_navigation;
#[path = "image_v5/candidate_merge_preview.rs"]
mod candidate_merge_preview;
#[path = "image_v5/draft_expression_catalog.rs"]
mod draft_expression_catalog;
#[path = "image_v5/function_instances.rs"]
mod function_instances;
#[path = "image_v5/hole_fill_suggestions.rs"]
mod hole_fill_suggestions;
#[path = "image_v5/hole_navigation.rs"]
mod hole_navigation;
#[path = "image_v5/literal_constructors.rs"]
mod literal_constructors;
#[path = "image_v5/retained_subjects.rs"]
mod retained_subjects;
#[path = "image_v5/source_review.rs"]
mod source_review;
#[path = "image_v5/string_builtin_constructors.rs"]
mod string_builtin_constructors;
#[path = "image_v5/task_economics.rs"]
mod task_economics;

fn replace_body(base: &ProjectCandidate, target: &str, value: i64) -> ProjectCandidate {
    let change = SemanticChange::new(
        base.revision().project_revision(),
        &json!({"kind":"replace_function_body","target":target,"body":{"kind":"i64","value":value}}),
    )
    .unwrap();
    base.apply(base.candidate_digest(), &change).unwrap()
}

fn retained_candidates(session: &mut VNextSession, project: &str) -> Value {
    // Existing explicit refresh exposes the retained inventory. With unchanged
    // source it supplies before/after registry observations for the read test.
    payload(bound(
        session,
        "workspace/refresh",
        json!({"expected_new_project_revision":project}),
    ))["retained_candidates"]
        .clone()
}
