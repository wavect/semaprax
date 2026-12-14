use std::io::ErrorKind;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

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

/// Reserve a fresh directory for callers that manage cleanup themselves.
pub fn reserve_in(parent: &Path, label: &str) -> PathBuf {
    // External tools receive these paths as arguments. Windows canonicalization
    // adds a verbatim prefix even for an ordinary drive path.
    #[cfg(windows)]
    let parent = std::path::absolute(parent).expect("resolve test fixture parent");
    #[cfg(not(windows))]
    let parent = parent.canonicalize().expect("resolve test fixture parent");
    loop {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!("semaprax-{label}-{}-{serial}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create test fixture {}: {error}", path.display()),
        }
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
