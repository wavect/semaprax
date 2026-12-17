//! Durable replacement of one file through a uniquely named sibling.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to a private sibling (`create_new`), sync it, copy the
/// target's permissions when it exists, then rename over `target`. The sibling
/// is removed on any failure, so the target is either old or complete.
pub(crate) fn replace_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // A plain write follows a symlinked target; renaming over the link would
    // replace it with a file, so stage beside the file it points to.
    let resolved = fs::canonicalize(target).ok();
    let target = resolved.as_deref().unwrap_or(target);
    let name = target.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "target must name a file")
    })?;
    let staged = target.with_file_name(format!(
        ".{}.{}-{}.staging",
        name.to_string_lossy(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let write = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if let Ok(metadata) = fs::metadata(target) {
            fs::set_permissions(&staged, metadata.permissions())?;
        }
        fs::rename(&staged, target)
    })();
    if write.is_err() {
        let _ = fs::remove_file(&staged);
    }
    write
}
