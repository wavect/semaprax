//! On-disk inputs and explicit source teardown for retained interpreter tests.
use crate::temp_dir::TempDir;
use semaprax::project::{with_authenticated_project, ProjectRevision};
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;

pub(crate) const PREPARED_FILES: [&str; 3] = ["semaprax.toml", "src/app.spx", "src/tests.spx"];

pub(crate) fn write_prepared_sources(root: &TempDir, manifest: &[u8], app: &str, tests: &str) {
    fs::create_dir(root.join("src")).unwrap();
    for (path, bytes) in
        PREPARED_FILES
            .into_iter()
            .zip([manifest, app.as_bytes(), tests.as_bytes()])
    {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(path))
            .unwrap()
            .write_all(bytes)
            .unwrap();
    }
}

pub(crate) fn checked_revision(manifest: &Path) -> Arc<ProjectRevision> {
    with_authenticated_project(manifest, |snapshot| {
        snapshot.check()?;
        Ok(snapshot.retain_revision())
    })
    .unwrap()
}

pub(crate) fn assert_source_inventory(root: &TempDir, expected: &[&str]) {
    let mut actual = Vec::new();
    for entry in fs::read_dir(root.path()).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if name == "src" {
            assert!(entry.file_type().unwrap().is_dir());
            for child in fs::read_dir(entry.path()).unwrap() {
                let child = child.unwrap();
                actual.push(format!("src/{}", child.file_name().into_string().unwrap()));
            }
        } else {
            actual.push(name);
        }
    }
    actual.sort();
    assert_eq!(actual, expected);
}

pub(crate) fn remove_sources<'a>(root: TempDir, files: impl IntoIterator<Item = &'a str>) {
    assert!(fs::symlink_metadata(root.join("src")).unwrap().is_dir());
    for relative in files {
        let path = root.join(relative);
        let metadata = fs::symlink_metadata(&path).unwrap();
        assert!(metadata.is_file() && !metadata.file_type().is_symlink());
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(root.join("src")).unwrap();
    fs::remove_dir(root.path()).unwrap();
}
