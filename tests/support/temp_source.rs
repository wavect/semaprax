use super::temp_dir::TempDir;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// Own the directory as long as a test can still refer to the source file.
pub(crate) struct TempSource {
    _directory: TempDir,
    path: PathBuf,
}

pub(crate) fn write_temp(source: &str) -> TempSource {
    write_named("source.spx", source)
}

pub(crate) fn write_named(name: &str, source: &str) -> TempSource {
    assert_eq!(
        Path::new(name).file_name(),
        Some(std::ffi::OsStr::new(name))
    );
    let directory = TempDir::new("source");
    let path = directory.join(name);
    std::fs::write(&path, source).unwrap();
    TempSource {
        _directory: directory,
        path,
    }
}

impl Deref for TempSource {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempSource {
    fn as_ref(&self) -> &Path {
        self
    }
}
