//! Source audits must see nested modules and report traversal failures.
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn collect(dir: &Path, found: &mut Vec<PathBuf>, descend: fn(&Path) -> bool) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("scan {}: {error}", dir.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| panic!("scan {}: {error}", dir.display()));
        let path = entry.path();
        let kind = entry
            .file_type()
            .unwrap_or_else(|error| panic!("inspect {}: {error}", path.display()));
        assert!(
            !kind.is_symlink(),
            "unexpected link in source audit: {}",
            path.display()
        );
        if kind.is_dir() {
            if descend(&path) {
                collect(&path, found, descend);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            assert!(kind.is_file(), "expected source file: {}", path.display());
            found.push(path);
        }
    }
}

/// Root first, then all descendants by depth and path. Only an absent
/// child directory is a leaf. A failed read must never shorten an audit.
pub(crate) fn module_source(root: &Path) -> String {
    let mut source =
        fs::read_to_string(root).unwrap_or_else(|error| panic!("read {}: {error}", root.display()));
    let directory = root.with_extension("");
    match fs::symlink_metadata(&directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return source,
        Err(error) => panic!("inspect {}: {error}", directory.display()),
        Ok(metadata) => assert!(
            metadata.is_dir(),
            "expected module directory: {}",
            directory.display()
        ),
    }
    let mut submodules = Vec::new();
    collect(&directory, &mut submodules, |_| true);
    submodules.sort_by(|a, b| {
        a.components()
            .count()
            .cmp(&b.components().count())
            .then_with(|| a.cmp(b))
    });
    for submodule in submodules {
        source.push('\n');
        source.push_str(
            &fs::read_to_string(&submodule)
                .unwrap_or_else(|error| panic!("read {}: {error}", submodule.display())),
        );
    }
    source
}
