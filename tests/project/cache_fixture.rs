//! Inputs and cold-build comparisons shared by the two project cache suites.
use crate::image_project::ProjectFixture;
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    with_authenticated_project, ProjectFrontendSource, ProjectManifest, ProjectRevision,
    ProjectSemanticImage,
};
use std::sync::Arc;
const PATHS: [&str; 4] = [
    "src/app.spx",
    "src/core.spx",
    "src/spare.spx",
    "src/tests.spx",
];
pub(super) struct Fixture(pub(super) ProjectFixture);
impl Fixture {
    pub(super) fn new() -> Self {
        let project = ProjectFixture::from_example(
            "project-cache",
            "calculator-project",
            &crate::image_project::CALCULATOR_FILES,
        );
        let root = project.path();
        let manifest = std::fs::read_to_string(root.join("semaprax.toml"))
            .unwrap()
            .replace(
                "\"src/tests.spx\"]",
                "\"src/spare.spx\", \"src/tests.spx\"]",
            );
        std::fs::write(root.join("semaprax.toml"), manifest).unwrap();
        let fixture = Self(project);
        fixture.write(
            "src/spare.spx",
            "module calculator.spare; @id(\"calculator.spare.value\") fn value() -> i64 { 3 }",
        );
        fixture
    }
    pub(super) fn frame_payload(label: &str) -> Self {
        Self(ProjectFixture::from_example(
            label,
            "frame-payload-project",
            &crate::image_project::module_files("src/frame.spx"),
        ))
    }
    pub(super) fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.0.path().join(path)).unwrap()
    }
    pub(super) fn write(&self, path: &str, source: &str) {
        self.0.write_source(path, source);
    }
    pub(super) fn replace(&self, path: &str, from: &str, to: &str) {
        let source = self.read(path);
        assert!(source.contains(from));
        self.write(path, &source.replace(from, to));
    }
    pub(super) fn manifest(&self) -> ProjectManifest {
        ProjectManifest::parse(&self.read("semaprax.toml")).unwrap()
    }
    pub(super) fn sources(&self) -> Vec<ProjectFrontendSource> {
        PATHS
            .iter()
            .map(|path| ProjectFrontendSource::new(path, &self.read(path)).unwrap())
            .collect()
    }
    pub(super) fn cold(&self) -> Result<Arc<ProjectRevision>, Vec<Diagnostic>> {
        with_authenticated_project(
            &self.0.manifest(),
            |snapshot| Ok(snapshot.retain_revision()),
        )
    }
}
pub(super) fn image(revision: Arc<ProjectRevision>) -> Arc<ProjectSemanticImage> {
    let expected = revision.project_revision().to_owned();
    Arc::new(ProjectSemanticImage::derive(revision, &expected).unwrap())
}
#[track_caller]
pub(super) fn same(cached: &Arc<ProjectRevision>, cold: Arc<ProjectRevision>) {
    assert_eq!(cached.project_revision(), cold.project_revision());
    assert_eq!(cached.workspace_revision(), cold.workspace_revision());
    assert_eq!(cached.workspace_manifest(), cold.workspace_manifest());
    assert_eq!(cached.sources(), cold.sources());
    assert_eq!(cached.semantic_graph(), cold.semantic_graph());
    let left = image(Arc::clone(cached));
    let right = image(cold);
    assert_eq!(left.image_digest(), right.image_digest());
    assert_eq!(left.to_json(), right.to_json());
}
pub(super) fn errors<T>(result: Result<T, Vec<Diagnostic>>) -> Vec<Diagnostic> {
    match result {
        Ok(_) => panic!("expected rejection"),
        Err(errors) => errors,
    }
}
