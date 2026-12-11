//! Isolated on-disk project inputs shared by candidate and image tests.
use super::temp_dir::TempDir;
use semaprax::image_transport::{VNextPolicy, VNextSession};
use semaprax::project::{with_authenticated_project, ProjectCandidate};
use std::fs;
use std::path::{Path, PathBuf};

const CALCULATOR_FILES: [&str; 4] = [
    "semaprax.toml",
    "src/app.spx",
    "src/core.spx",
    "src/tests.spx",
];

pub(crate) struct ProjectFixture(TempDir);

#[allow(dead_code, reason = "candidate and image harnesses use different parts of the fixture")]
impl ProjectFixture {
    pub(crate) fn calculator() -> Self {
        let fixture = Self::new("image-calculator");
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
        for path in CALCULATOR_FILES {
            fs::copy(example.join(path), fixture.path().join(path)).unwrap();
        }
        fixture
    }

    pub(crate) fn new(label: &str) -> Self {
        let root = TempDir::new(label);
        fs::create_dir(root.join("src")).unwrap();
        Self(root)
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

    pub(crate) fn vnext_session(&self, policy: VNextPolicy) -> VNextSession {
        VNextSession::open(&self.manifest(), policy).unwrap()
    }

    pub(crate) fn calculator_bytes(&self) -> Vec<Vec<u8>> {
        CALCULATOR_FILES
            .iter()
            .map(|path| fs::read(self.path().join(path)).unwrap())
            .collect()
    }
}
