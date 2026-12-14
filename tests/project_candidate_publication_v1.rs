//! Managed publication bridge regressions.
use std::fs::{File, OpenOptions};
use std::path::Path;

use fs2::FileExt;
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    apply_candidate_publication, prepare_candidate_publication, ProjectCandidate,
    ProjectCandidatePublication, SemanticChange,
};
use semaprax::{semantic_workspace, workspace_graph};
use serde_json::{json, Value};

#[path = "support/image_project.rs"]
mod image_project;
#[path = "support/temp_dir.rs"]
mod temp_dir;

use image_project::ProjectFixture as Fixture;

impl Fixture {
    fn managed_calculator() -> Self {
        let project = Self::calculator_named("candidate-publication");
        let paths = project.path().join("paths.json");
        let path_set = concat!(
            r#"{"schema":"semaprax.workspace-semantic-path-set.v1","files":["#,
            r#"{"path":"src/app.spx"},{"path":"src/core.spx"},{"path":"src/tests.spx"}]}"#,
            "\n",
        );
        std::fs::write(&paths, path_set).unwrap();
        let project = project.into_canonical();
        semantic_workspace::initialize(project.path(), &paths).unwrap();
        project
    }
    fn candidate(&self) -> ProjectCandidate {
        let root = self.open_candidate();
        let change = SemanticChange::new(
            root.revision().project_revision(),
            &json!({
                "kind": "change_function_signature",
                "target": "calculator.add",
                "append_parameters": [{
                    "name": "unused",
                    "type": "i64",
                    "argument": {"kind": "i64", "value": 0}
                }]
            }),
        )
        .unwrap();
        root.apply(root.candidate_digest(), &change).unwrap()
    }
    fn workspace_revision(&self) -> String {
        workspace_graph::snapshot(self.path(), "calculator.app")
            .unwrap()
            .workspace_revision()
            .to_owned()
    }
    fn prepare(&self, candidate: &ProjectCandidate) -> ProjectCandidatePublication {
        prepare_candidate_publication(
            candidate,
            candidate.candidate_digest(),
            self.path(),
            &self.manifest(),
            &self.workspace_revision(),
        )
        .unwrap()
    }
    fn lock(&self) -> File {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.path().join(".semaprax-workspace/LOCK"))
            .unwrap()
    }
}
fn diagnostics<T>(result: Result<T, Vec<Diagnostic>>, code: &str) {
    match result {
        Ok(_) => panic!("expected {code}"),
        Err(errors) => assert!(errors.iter().any(|error| error.code == code), "{errors:?}"),
    }
}
fn managed_source(root: &Path, workspace_revision: &str, path: &str) -> String {
    let revision = workspace_revision.strip_prefix("sha256:").unwrap();
    std::fs::read_to_string(
        root.join(".semaprax-workspace")
            .join("generations")
            .join(revision)
            .join("files")
            .join(path),
    )
    .unwrap()
}

#[test]
fn prepare_is_read_only_and_apply_changes_only_the_managed_active_generation() {
    let fixture = Fixture::managed_calculator();
    let candidate = fixture.candidate();
    let before = fixture.inventory();
    let base = fixture.workspace_revision();
    let proof = fixture.prepare(&candidate);
    assert_eq!(fixture.inventory(), before);
    let proposal: Value = serde_json::from_str(proof.proposal()).unwrap();
    assert!(proposal["changes"].as_array().unwrap().len() >= 2);
    assert_eq!(proposal["base_workspace_revision"], base);
    let repeated = fixture.prepare(&candidate);
    assert_eq!(proof.to_json(), repeated.to_json());
    let receipt = apply_candidate_publication(
        &candidate,
        candidate.candidate_digest(),
        fixture.path(),
        &fixture.manifest(),
        &base,
        proof.to_json().as_bytes(),
    )
    .unwrap();
    let receipt: Value = serde_json::from_str(&receipt).unwrap();
    assert_eq!(receipt["result"], "managed_generation_published");
    assert_eq!(receipt["git_commit"], "not_performed");
    let managed = workspace_graph::snapshot(fixture.path(), "calculator.app").unwrap();
    assert_eq!(
        managed.workspace_revision(),
        proof.candidate_workspace_revision()
    );
    assert_ne!(managed.workspace_revision(), base);
    for module in managed.modules() {
        let expected = candidate
            .revision()
            .sources()
            .iter()
            .find(|source| source.path() == module.path())
            .unwrap();
        assert_eq!(module.source_graph_schema(), expected.source_graph_schema());
        assert_eq!(module.source_revision(), expected.source_revision());
        assert_eq!(module.source_digest(), expected.source_digest());
    }
    for expected in candidate.revision().sources() {
        assert_eq!(
            managed_source(
                fixture.path(),
                managed.workspace_revision(),
                expected.path()
            ),
            expected.source()
        );
        assert_eq!(
            std::fs::read(fixture.path().join(expected.path())).unwrap(),
            before[Path::new(expected.path())].as_deref().unwrap()
        );
    }
    assert_eq!(
        std::fs::read(fixture.manifest()).unwrap(),
        before[Path::new("semaprax.toml")].as_deref().unwrap()
    );
    let after = fixture.inventory();
    diagnostics(
        apply_candidate_publication(
            &candidate,
            candidate.candidate_digest(),
            fixture.path(),
            &fixture.manifest(),
            &base,
            proof.to_json().as_bytes(),
        ),
        "SPX-G247",
    );
    assert_eq!(fixture.inventory(), after);
}

#[test]
fn proof_tamper_approval_and_host_substitution_reject_before_any_generation_write() {
    let fixture = Fixture::managed_calculator();
    let candidate = fixture.candidate();
    let proof = fixture.prepare(&candidate);
    let before = fixture.inventory();
    let base = fixture.workspace_revision();
    let mut bad = proof.to_json().as_bytes().to_vec();
    bad.push(b' ');
    diagnostics(
        apply_candidate_publication(
            &candidate,
            candidate.candidate_digest(),
            fixture.path(),
            &fixture.manifest(),
            &base,
            &bad,
        ),
        "SPX-G247",
    );
    diagnostics(
        apply_candidate_publication(
            &candidate,
            &format!("sha256:{}", "0".repeat(64)),
            fixture.path(),
            &fixture.manifest(),
            &base,
            proof.to_json().as_bytes(),
        ),
        "SPX-G247",
    );
    let other = Fixture::managed_calculator();
    let other_before = other.inventory();
    diagnostics(
        apply_candidate_publication(
            &candidate,
            candidate.candidate_digest(),
            other.path(),
            &other.manifest(),
            &base,
            proof.to_json().as_bytes(),
        ),
        "SPX-G247",
    );
    assert_eq!(other.inventory(), other_before);
    assert_eq!(fixture.inventory(), before);
}

#[test]
fn existing_exclusive_lock_is_required_before_replay_or_candidate_approval_checks() {
    let fixture = Fixture::managed_calculator();
    let candidate = fixture.candidate();
    let proof = fixture.prepare(&candidate);
    let base = fixture.workspace_revision();
    let before = fixture.inventory();
    let lock = fixture.lock();
    lock.try_lock_exclusive().unwrap();
    let wrong = format!("sha256:{}", "0".repeat(64));
    diagnostics(
        prepare_candidate_publication(
            &candidate,
            &wrong,
            fixture.path(),
            &fixture.manifest(),
            &base,
        ),
        "SPX-I210",
    );
    diagnostics(
        apply_candidate_publication(
            &candidate,
            &wrong,
            fixture.path(),
            &fixture.manifest(),
            &base,
            proof.to_json().as_bytes(),
        ),
        "SPX-I210",
    );
    FileExt::unlock(&lock).unwrap();
    assert_eq!(fixture.inventory(), before);
}

#[test]
fn raw_source_drift_and_single_changed_file_never_pad_or_publish() {
    let fixture = Fixture::managed_calculator();
    let root = fixture.open_candidate();
    let before = fixture.inventory();
    let renamed = root
        .apply(
            root.candidate_digest(),
            &SemanticChange::new(
                root.revision().project_revision(),
                &json!({"kind":"rename_declaration","target":"calculator.add","name":"sum"}),
            )
            .unwrap(),
        )
        .unwrap();
    diagnostics(
        prepare_candidate_publication(
            &renamed,
            renamed.candidate_digest(),
            fixture.path(),
            &fixture.manifest(),
            &fixture.workspace_revision(),
        ),
        "SPX-G245",
    );
    assert_eq!(fixture.inventory(), before);
    let candidate = fixture.candidate();
    let proof = fixture.prepare(&candidate);
    let base = fixture.workspace_revision();
    let path = fixture.path().join("src/core.spx");
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, original.replace("left + right", "left - right")).unwrap();
    let changed = fixture.inventory();
    assert!(apply_candidate_publication(
        &candidate,
        candidate.candidate_digest(),
        fixture.path(),
        &fixture.manifest(),
        &base,
        proof.to_json().as_bytes()
    )
    .is_err());
    assert_eq!(fixture.inventory(), changed);
    assert_eq!(fixture.workspace_revision(), base);
}
