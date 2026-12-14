//! Private source fixtures for file-based compiler tests.
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) struct TempSource(PathBuf);

impl TempSource {
    pub(crate) fn write(source: &str, label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self::reserve(source, label, &NEXT)
    }

    fn reserve(source: &str, label: &str, next: &AtomicUsize) -> Self {
        let parent = std::env::temp_dir();
        loop {
            let serial = next.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                "semaprax-{label}-{}-{serial}.spx",
                std::process::id()
            ));
            let file = match std::fs::File::create_new(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create {}: {error}", path.display()),
            };
            // Close the file before cleanup even if a write fails.
            let guard = Self(path);
            let mut writer = file;
            writer
                .write_all(source.as_bytes())
                .expect("write fixture source");
            return guard;
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl std::ops::Deref for TempSource {
    type Target = Path;

    fn deref(&self) -> &Path {
        self.path()
    }
}

impl AsRef<Path> for TempSource {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl Drop for TempSource {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.path());
    }
}

#[test]
fn source_collision_preserves_the_existing_file_and_cleans_up_on_unwind() {
    let label = "source-collision";
    let existing = TempSource::reserve("keep", label, &AtomicUsize::new(0));
    let mut created = None;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let other = TempSource::reserve("other", label, &AtomicUsize::new(0));
        created = Some(other.to_path_buf());
        panic!("simulated test failure");
    }));
    assert!(result.is_err());
    let created = created.unwrap();
    assert_ne!(existing.path(), created);
    assert!(!created.exists());
    assert_eq!(std::fs::read(existing.path()).unwrap(), b"keep");
}
