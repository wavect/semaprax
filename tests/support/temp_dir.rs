use std::ops::Deref;
use std::path::{Path, PathBuf};

#[path = "reserve_dir.rs"]
mod reserve_dir;
pub use reserve_dir::reserve_in;

/// A directory reserved by this test invocation and released when its owner drops.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        Self::new_in(&std::env::temp_dir(), label)
    }

    /// Keep the canonical spelling used by native publisher path checks,
    /// including the Windows verbatim prefix.
    #[allow(dead_code, reason = "only some fixtures require canonical paths")]
    pub fn new_canonical(label: &str) -> Self {
        Self::new(label).into_canonical()
    }

    pub fn into_canonical(mut self) -> Self {
        self.0 = self.0.canonicalize().expect("canonical fixture root");
        self
    }

    pub fn new_in(parent: &Path, label: &str) -> Self {
        Self(reserve_in(parent, label))
    }

    /// Consume the reservation when a test needs to assert successful cleanup.
    #[allow(dead_code, reason = "only some harnesses require checked removal")]
    pub fn close(mut self) -> std::io::Result<()> {
        std::fs::remove_dir_all(std::mem::take(&mut self.0))
    }

    /// Require that the test accounted for every entry before releasing the directory.
    #[allow(dead_code, reason = "only some harnesses require an empty directory")]
    pub fn close_empty(mut self) -> std::io::Result<()> {
        std::fs::remove_dir(&self.0)?;
        self.0.clear();
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        self.path()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
