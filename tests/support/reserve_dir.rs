use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Reserve a fresh directory for callers that manage cleanup themselves.
pub fn reserve_in(parent: &Path, label: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    reserve_with_counter(parent, label, &NEXT)
}

pub(super) fn reserve_with_counter(parent: &Path, label: &str, next: &AtomicU64) -> PathBuf {
    // External tools receive these paths as arguments. Windows canonicalization
    // adds a verbatim prefix even for an ordinary drive path.
    #[cfg(windows)]
    let parent = std::path::absolute(parent).expect("resolve test fixture parent");
    #[cfg(not(windows))]
    let parent = parent.canonicalize().expect("resolve test fixture parent");
    loop {
        let serial = next.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!("semaprax-{label}-{}-{serial}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create test fixture {}: {error}", path.display()),
        }
    }
}
