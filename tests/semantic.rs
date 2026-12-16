//! Single-file semantic operations and the evidence they emit: impact, review,
//! patch application and its versioned evidence capsules, diagnostic repair, and
//! the durable draft, candidate and image stores.
//!
//! One harness binary for the semantic-operation subject that works on a single
//! source file, as distinct from the managed workspace, which has its own
//! harness in `tests/workspace.rs`. Each module below was its own integration
//! test binary and every one statically linked the whole compiler, so the family
//! cost thirteen executables to express one subject. The modules stay
//! independent: each reserves a fresh temporary directory and asserts only
//! over its own fixtures.
//!
//! Two semantic files are deliberately not modules here:
//!
//!   - `semantic_cache_store_cli_v1` and `semantic_workspace_transaction_v1`
//!     each re-invoke their own test binary. A self-invocation selects a test by
//!     its full path, so merging either would prefix its selector and the helper
//!     would silently stop running.
//!
//! `mod` in a test crate root resolves against `tests/`, so each module names
//! its file explicitly.

#[path = "support/calculator_project.rs"]
mod calculator_project;
#[path = "support/diagnostic.rs"]
mod diagnostic;
#[path = "support/installed_envelope.rs"]
mod installed_envelope;
#[path = "semantic/patch_fixture.rs"]
mod patch_fixture;
// Only the durable archive CLI scenarios pipe a child, and they are gated to
// these targets.
#[cfg(all(
    unix,
    any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "redox"
    )
))]
#[path = "support/piped_command.rs"]
mod piped_command;
#[path = "support/report_digest.rs"]
mod report_support;
#[path = "support/temp_dir.rs"]
mod temp_dir;

#[path = "semantic/automatic_candidate_draft_lifecycle.rs"]
mod automatic_candidate_draft_lifecycle;
#[path = "semantic/candidate_archive_cli.rs"]
mod candidate_archive_cli;
#[path = "semantic/diagnostic_repair.rs"]
mod diagnostic_repair;
#[path = "semantic/draft_archive_cli.rs"]
mod draft_archive_cli;
#[path = "semantic/draft_archive_store.rs"]
mod draft_archive_store;
#[path = "semantic/image_store.rs"]
mod image_store;
#[path = "semantic/impact.rs"]
mod impact;
#[path = "semantic/installed_fix_plan.rs"]
mod installed_fix_plan;
#[path = "semantic/patch.rs"]
mod patch;
#[path = "semantic/patch_evidence_v1.rs"]
mod patch_evidence_v1;
#[path = "semantic/patch_evidence_v2.rs"]
mod patch_evidence_v2;
#[path = "semantic/patch_v2.rs"]
mod patch_v2;
#[path = "semantic/patch_v3.rs"]
mod patch_v3;
#[path = "semantic/retention_store.rs"]
mod retention_store;
#[path = "semantic/review.rs"]
mod review;
#[path = "semantic/target_evidence.rs"]
mod target_evidence;
#[path = "semantic/verify_front.rs"]
mod verify_front;

#[cfg(all(
    unix,
    any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "redox"
    )
))]
fn draft_candidate(
    label: &str,
) -> (
    temp_dir::TempDir,
    std::sync::Arc<semaprax::project::ProjectCandidate>,
) {
    use semaprax::project::{with_authenticated_project, ProjectCandidate};
    let root = temp_dir::TempDir::new(label);
    let project = root.join("project");
    std::fs::create_dir(&project).unwrap();
    calculator_project::copy_into(&project);
    let candidate = with_authenticated_project(&project.join("semaprax.toml"), |snapshot| {
        ProjectCandidate::open(snapshot.retain_revision(), snapshot.project_revision())
            .map(std::sync::Arc::new)
    })
    .unwrap();
    (root, candidate)
}

fn sha256(value: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(value.as_bytes()))
    )
}
