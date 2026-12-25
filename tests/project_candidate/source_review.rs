//! Closed source reviews, digest binding and checkout drift.
use crate::image_project::ProjectFixture;
use crate::report_digest::domain_digest as digest;
use semaprax::project::{
    ProjectCandidate, SemanticChange, MAX_PROJECT_CANDIDATE_SOURCE_REVIEW_BYTES,
    PROJECT_CANDIDATE_SOURCE_REVIEW_SCHEMA,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn review(candidate: &ProjectCandidate) -> Value {
    let text = candidate
        .source_review(candidate.candidate_digest())
        .unwrap();
    assert!(text.len() <= MAX_PROJECT_CANDIDATE_SOURCE_REVIEW_BYTES);
    assert!(text.ends_with('\n'));
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report.as_object().unwrap().len(), 7);
    assert_eq!(report["schema"], PROJECT_CANDIDATE_SOURCE_REVIEW_SCHEMA);
    assert_eq!(report["candidate_revision"], candidate.candidate_digest());
    assert_eq!(
        report["base_project_revision"],
        candidate.base_revision().project_revision()
    );
    assert_eq!(
        report["candidate_project_revision"],
        candidate.revision().project_revision()
    );
    assert_eq!(report["source_authority"], false);
    let mut body = report.clone();
    let revision = body
        .as_object_mut()
        .unwrap()
        .remove("report_revision")
        .unwrap();
    assert_eq!(
        revision,
        digest(
            b"semaprax.project-candidate-source-review.v1\0",
            format!("{body}\n").as_bytes()
        )
    );
    report
}

#[test]
fn unchanged_candidate_has_a_closed_empty_review_and_stale_selectors_fail() {
    let fixture = ProjectFixture::calculator();
    let disk = fixture.calculator_bytes();
    let candidate = fixture.open_candidate();
    let report = review(&candidate);
    assert_eq!(report["files"], json!([]));
    assert_eq!(review(&fixture.open_candidate()), report);
    let stale = format!("sha256:{}", "0".repeat(64));
    assert_ne!(candidate.candidate_digest(), stale);
    assert_eq!(
        candidate.source_review(&stale).unwrap_err()[0].code,
        "SPX-G224"
    );
    assert_eq!(
        candidate.source_review("invalid").unwrap_err()[0].code,
        "SPX-G222"
    );
    assert_eq!(fixture.calculator_bytes(), disk);
}

#[test]
fn signature_evolution_review_reconstructs_exact_source_pairs_and_existing_diffs() {
    let fixture = ProjectFixture::calculator();
    let disk = fixture.calculator_bytes();
    let base = fixture.open_candidate();
    let change = SemanticChange::new(
        base.revision().project_revision(),
        &json!({
            "kind":"change_function_signature", "target":"calculator.add",
            "append_parameters":[{"name":"offset","type":"i64","argument":{"kind":"i64","value":0}}]
        }),
    )
    .unwrap();
    let candidate = base.apply(base.candidate_digest(), &change).unwrap();
    let old_bytes = candidate.to_json().to_owned();
    let old_report: Value = serde_json::from_str(&old_bytes).unwrap();
    let report = review(&candidate);
    let files = report["files"].as_array().unwrap();
    assert!(files.len() >= 2);
    assert!(files
        .windows(2)
        .all(|rows| rows[0]["path"].as_str() < rows[1]["path"].as_str()));
    let old_changes = old_report["source_changes"].as_array().unwrap();
    assert_eq!(files.len(), old_changes.len());
    for row in files {
        assert_eq!(row.as_object().unwrap().len(), 7);
        let path = row["path"].as_str().unwrap();
        let before = base
            .revision()
            .sources()
            .iter()
            .find(|source| source.path() == path)
            .unwrap();
        let after = candidate
            .revision()
            .sources()
            .iter()
            .find(|source| source.path() == path)
            .unwrap();
        assert_ne!(before.source(), after.source());
        assert_eq!(row["base_source"], before.source());
        assert_eq!(row["candidate_source"], after.source());
        assert_eq!(row["base_digest"], before.source_digest());
        assert_eq!(row["candidate_digest"], after.source_digest());
        for (source, field) in [
            (before.source(), "base_digest"),
            (after.source(), "candidate_digest"),
        ] {
            assert_eq!(
                row[field],
                digest(
                    b"semaprax.semantic-review.source-digest.v1\0",
                    source.as_bytes()
                )
            );
        }
        let old = old_changes.iter().find(|old| old["path"] == path).unwrap();
        assert_eq!(row["candidate_source"], old["replacement_source"]);
        assert_eq!(row["source_diff"], old["source_diff"]);
        assert_eq!(row["source_diff_digest"], old["source_diff_digest"]);
        assert_eq!(
            row["source_diff_digest"],
            digest(
                b"semaprax.candidate.source-diff.v1\0",
                row["source_diff"].as_str().unwrap().as_bytes()
            )
        );
    }
    let replayed = ProjectCandidate::replay(
        Arc::clone(base.revision()),
        base.revision().project_revision(),
        &[change],
        old_bytes.as_bytes(),
    )
    .unwrap();
    assert_eq!(review(&replayed), report);
    assert_eq!(candidate.to_json(), old_bytes);
    assert_eq!(fixture.calculator_bytes(), disk);
}

#[test]
fn sibling_reviews_and_live_checkout_bytes_do_not_replace_retained_source_identity() {
    let fixture = ProjectFixture::calculator();
    let base = fixture.open_candidate();
    let replace = |value| {
        let change = SemanticChange::new(base.revision().project_revision(), &json!({
            "kind":"replace_function_body", "target":"calculator.add", "body":{"kind":"i64","value":value}
        })).unwrap();
        base.apply(base.candidate_digest(), &change).unwrap()
    };
    let left = replace(23);
    let right = replace(24);
    let left_report = review(&left);
    let right_report = review(&right);
    assert_ne!(
        left_report["report_revision"],
        right_report["report_revision"]
    );
    assert_eq!(
        left_report["base_project_revision"],
        right_report["base_project_revision"]
    );
    assert_eq!(
        left.source_review(right.candidate_digest()).unwrap_err()[0].code,
        "SPX-G224"
    );
    std::fs::write(
        fixture.path().join("src/core.spx"),
        b"manual checkout drift\n",
    )
    .unwrap();
    // The pure library reviews its retained revision, never an arbitrary path.
    // Live-source authentication belongs to the separate transport/host owner.
    assert_eq!(review(&left), left_report);
    assert_eq!(review(&right), right_report);
    assert_eq!(
        std::fs::read(fixture.path().join("src/core.spx")).unwrap(),
        b"manual checkout drift\n"
    );
}

/// The review derives the last change again and applies the ones before it.
#[test]
fn a_longer_history_has_the_review_of_its_replay() {
    let fixture = ProjectFixture::calculator();
    let base = fixture.open_candidate();
    let change = |revision: &str, name: &str| {
        SemanticChange::new(
            revision,
            &json!({"kind":"rename_declaration","target":"calculator.add","name":name}),
        )
        .unwrap()
    };
    let first = change(base.revision().project_revision(), "plus");
    let between = base.apply(base.candidate_digest(), &first).unwrap();
    let second = change(between.revision().project_revision(), "sum");
    let candidate = between.apply(between.candidate_digest(), &second).unwrap();
    let replayed = ProjectCandidate::replay(
        Arc::clone(base.revision()),
        base.revision().project_revision(),
        &[first, second],
        candidate.to_json().as_bytes(),
    )
    .unwrap();
    let report = review(&candidate);
    assert_eq!(review(&replayed), report);
    assert!(report["files"].as_array().unwrap().iter().any(|row| {
        row["candidate_source"]
            .as_str()
            .unwrap()
            .contains("fn sum(")
    }));
}
