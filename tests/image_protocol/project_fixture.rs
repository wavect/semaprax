use std::fs;
use std::path::{Path, PathBuf};

use semaprax::image_transport::{ImageHostCapability, ImageSession, VNextPolicy, VNextSession};
use semaprax::project::{with_authenticated_project, ProjectSemanticImage};

use super::temp_dir::TempDir;

const CALCULATOR_FILES: [&str; 4] = [
    "semaprax.toml",
    "src/app.spx",
    "src/core.spx",
    "src/tests.spx",
];

pub(super) struct ProjectFixture(TempDir);

impl ProjectFixture {
    pub(super) fn calculator() -> Self {
        let fixture = Self::new("image-protocol-calculator");
        let example = example_path("calculator-project");
        for path in CALCULATOR_FILES {
            fs::copy(example.join(path), fixture.path().join(path)).unwrap();
        }
        fixture
    }

    pub(super) fn example_sources(example: &str) -> Self {
        let fixture = Self::new("image-protocol-example");
        let example = example_path(example);
        fs::copy(example.join("semaprax.toml"), fixture.manifest()).unwrap();
        for entry in fs::read_dir(example.join("src")).unwrap() {
            let entry = entry.unwrap();
            if entry.path().extension().is_some_and(|ext| ext == "spx") {
                fs::copy(
                    entry.path(),
                    fixture.path().join("src").join(entry.file_name()),
                )
                .unwrap();
            }
        }
        fixture
    }

    fn new(label: &str) -> Self {
        let root = TempDir::new(label);
        fs::create_dir(root.join("src")).unwrap();
        Self(root)
    }

    pub(super) fn path(&self) -> &Path {
        self.0.path()
    }

    pub(super) fn manifest(&self) -> PathBuf {
        self.path().join("semaprax.toml")
    }

    pub(super) fn image(&self) -> ProjectSemanticImage {
        with_authenticated_project(&self.manifest(), |snapshot| {
            ProjectSemanticImage::derive(snapshot.retain_revision(), snapshot.project_revision())
        })
        .unwrap()
    }

    pub(super) fn image_session(&self, capability: ImageHostCapability) -> ImageSession {
        ImageSession::open(&self.manifest(), capability).unwrap()
    }

    pub(super) fn vnext_session(&self, policy: VNextPolicy) -> VNextSession {
        VNextSession::open(&self.manifest(), policy).unwrap()
    }

    pub(super) fn calculator_bytes(&self) -> Vec<Vec<u8>> {
        CALCULATOR_FILES
            .iter()
            .map(|path| fs::read(self.path().join(path)).unwrap())
            .collect()
    }

    pub(super) fn replace_core(&self, transform: impl FnOnce(String) -> String) {
        let path = self.path().join("src/core.spx");
        let source = transform(fs::read_to_string(&path).unwrap());
        let canonical = semaprax::format::canonical(&semaprax::parse(&source, "core.spx").unwrap());
        fs::write(path, canonical).unwrap();
    }
}

fn example_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
}
