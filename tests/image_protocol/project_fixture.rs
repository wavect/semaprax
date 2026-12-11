use std::fs;
use std::path::Path;

use semaprax::image_transport::{ImageHostCapability, ImageSession};
use semaprax::project::{with_authenticated_project, ProjectSemanticImage};

pub(super) use crate::image_project::ProjectFixture;

impl ProjectFixture {
    pub(super) fn example_sources(example: &str) -> Self {
        let fixture = Self::new("image-protocol-example");
        let example = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(example);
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

    pub(super) fn image(&self) -> ProjectSemanticImage {
        with_authenticated_project(&self.manifest(), |snapshot| {
            ProjectSemanticImage::derive(snapshot.retain_revision(), snapshot.project_revision())
        })
        .unwrap()
    }

    pub(super) fn image_session(&self, capability: ImageHostCapability) -> ImageSession {
        ImageSession::open(&self.manifest(), capability).unwrap()
    }

    pub(super) fn replace_core(&self, transform: impl FnOnce(String) -> String) {
        let path = self.path().join("src/core.spx");
        let source = transform(fs::read_to_string(&path).unwrap());
        let canonical = semaprax::format::canonical(&semaprax::parse(&source, "core.spx").unwrap());
        fs::write(path, canonical).unwrap();
    }
}
