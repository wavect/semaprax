//! Isolated inputs for commands that operate on a project directory.
use crate::image_project::ProjectFixture;
pub(super) use crate::standalone_cli::cli;
use crate::temp_dir::TempDir;
use std::fs;
use std::path::Path;

impl ProjectFixture {
    pub(super) fn cli(&self, arguments: &[&str]) -> std::process::Output {
        cli(self.path(), arguments)
    }
}

pub(super) struct Fixture {
    pub(super) root: TempDir,
}

impl Fixture {
    pub(super) fn new(label: &str) -> Self {
        Self {
            root: TempDir::new(label),
        }
    }
}

pub(super) fn calculator(label: &str) -> Fixture {
    Fixture {
        root: crate::calculator_project::calculator(label),
    }
}

// Resolution needs a real source tree but does not read the consumer's modules.
// Only the resolution fixture creates a cache. Add/fetch tests assert its absence.
pub(super) fn consumer(label: &str, manifest: &str) -> TempDir {
    let root = TempDir::new(label);
    fs::create_dir(root.join("src")).unwrap();
    for file in ["app.spx", "core.spx", "tests.spx"] {
        fs::write(root.join("src").join(file), "module consumer.stub;\n").unwrap();
    }
    fs::write(root.join("semaprax.toml"), manifest).unwrap();
    root
}

pub(super) fn example_fixture(label: &str, example: &str, manifest: Option<&str>) -> Fixture {
    let root = TempDir::new(label);
    fs::create_dir(root.join("src")).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(example);
    for entry in fs::read_dir(source.join("src")).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), root.join("src").join(entry.file_name())).unwrap();
    }
    match manifest {
        Some(manifest) => fs::write(root.join("semaprax.toml"), manifest).unwrap(),
        None => {
            fs::copy(source.join("semaprax.toml"), root.join("semaprax.toml")).unwrap();
        }
    }
    Fixture { root }
}

#[track_caller]
pub(super) fn replace_exactly_once(source: &str, needle: &str, replacement: &str) -> String {
    assert_eq!(
        source.matches(needle).count(),
        1,
        "fixture mutation needle must match exactly once: {needle}"
    );
    source.replacen(needle, replacement, 1)
}
