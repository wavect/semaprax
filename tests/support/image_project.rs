//! Isolated on-disk project inputs shared by candidate, image and workspace tests.
use super::temp_dir::TempDir;
use semaprax::image_transport::{VNextPolicy, VNextSession};
use semaprax::project::{with_authenticated_project, ProjectCandidate, ProjectRevision};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const CALCULATOR_FILES: [&str; 4] = APP_CORE_TEST_FILES;

pub(crate) const APP_CORE_TEST_FILES: [&str; 4] = module_files("src/core.spx");

pub(crate) const fn module_files(module: &str) -> [&str; 4] {
    ["semaprax.toml", "src/app.spx", module, "src/tests.spx"]
}

pub(crate) struct ProjectFixture(TempDir);

#[allow(
    dead_code,
    reason = "integration harnesses use different parts of the fixture"
)]
impl ProjectFixture {
    pub(crate) fn calculator() -> Self {
        Self::calculator_named("image-calculator")
    }

    pub(crate) fn calculator_named(label: &str) -> Self {
        Self::from_example(label, "calculator-project", &CALCULATOR_FILES)
    }

    pub(crate) fn from_example(label: &str, name: &str, files: &[&str]) -> Self {
        let fixture = Self::new(label);
        let example = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(name);
        for &path in files {
            fs::copy(example.join(path), fixture.path().join(path)).unwrap();
        }
        fixture
    }

    pub(crate) fn from_sources(label: &str, manifest: &str, sources: &[(&str, &str)]) -> Self {
        let fixture = Self::new(label);
        fs::write(fixture.manifest(), manifest).unwrap();
        for &(path, source) in sources {
            fixture.write_source(path, source);
        }
        fixture
    }

    pub(crate) fn write_source(&self, path: &str, source: &str) {
        let parsed = semaprax::parse(source, path).unwrap();
        fs::write(self.path().join(path), semaprax::format::canonical(&parsed)).unwrap();
    }

    pub(crate) fn new(label: &str) -> Self {
        let root = TempDir::new(label);
        fs::create_dir(root.join("src")).unwrap();
        Self(root)
    }

    pub(crate) fn into_canonical(self) -> Self {
        Self(self.0.into_canonical())
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    pub(crate) fn manifest(&self) -> PathBuf {
        self.path().join("semaprax.toml")
    }

    pub(crate) fn open_candidate(&self) -> ProjectCandidate {
        with_authenticated_project(&self.manifest(), |snapshot| {
            ProjectCandidate::open(snapshot.retain_revision(), snapshot.project_revision())
        })
        .unwrap()
    }

    pub(crate) fn semantic_image(&self) -> semaprax::project::ProjectSemanticImage {
        with_authenticated_project(&self.manifest(), |snapshot| {
            semaprax::project::ProjectSemanticImage::derive(
                snapshot.retain_revision(),
                snapshot.project_revision(),
            )
        })
        .unwrap()
    }

    pub(crate) fn project_revision(&self) -> String {
        with_authenticated_project(&self.manifest(), |snapshot| {
            Ok(snapshot.project_revision().to_owned())
        })
        .unwrap()
    }

    pub(crate) fn revision(&self) -> Arc<ProjectRevision> {
        with_authenticated_project(&self.manifest(), |snapshot| Ok(snapshot.retain_revision()))
            .unwrap()
    }

    pub(crate) fn vnext_session(&self, policy: VNextPolicy) -> VNextSession {
        VNextSession::open(&self.manifest(), policy).unwrap()
    }

    pub(crate) fn inventory(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        inventory(self.path())
    }

    pub(crate) fn calculator_bytes(&self) -> Vec<Vec<u8>> {
        self.file_bytes(&CALCULATOR_FILES)
    }

    pub(crate) fn named_file_bytes(
        &self,
        paths: &[&str],
    ) -> std::collections::BTreeMap<String, Vec<u8>> {
        paths
            .iter()
            .map(|&path| (path.to_owned(), fs::read(self.path().join(path)).unwrap()))
            .collect()
    }

    pub(crate) fn file_bytes(&self, paths: &[&str]) -> Vec<Vec<u8>> {
        paths
            .iter()
            .map(|path| fs::read(self.path().join(path)).unwrap())
            .collect()
    }
}

/// Include unexpected files in no-write checks. Preserve native paths.
/// Directories use None so an empty file cannot replace one undetected.
/// Distinct filenames cannot collapse to the same lossy display string.
pub(crate) fn inventory(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut pending = vec![root.to_owned()];
    let mut files = BTreeMap::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            let relative = path.strip_prefix(root).unwrap().to_owned();
            let content = if kind.is_dir() {
                pending.push(path);
                None
            } else {
                assert!(kind.is_file(), "unexpected fixture entry {path:?}");
                Some(fs::read(path).unwrap())
            };
            assert!(files.insert(relative, content).is_none());
        }
    }
    files
}
