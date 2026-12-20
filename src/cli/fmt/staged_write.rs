//! Single-file staged writes. Only remove a sibling after winning create_new.

use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Screen obvious refusals before a project starts making changes. This is
/// not a lock or an atomic transaction across several independently named files.
pub(super) fn preflight(target: &Path) -> io::Result<()> {
    inspect(&fs::symlink_metadata(target)?)
}

fn inspect(metadata: &Metadata) -> io::Result<()> {
    if !metadata.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(io::Error::other("cannot replace a multiply linked file"));
        }
        if metadata.mode() & 0o7000 != 0 {
            return Err(io::Error::other("cannot preserve special mode bits"));
        }
    }
    Ok(())
}

pub(crate) fn replace_file(target: &Path, bytes: &[u8]) -> io::Result<()> {
    // Preserve the existing shared writer's resolution of a live symlink.
    // The formatter separately refuses symlinks before reading the input.
    let resolved = match fs::canonicalize(target) {
        Ok(path) => path,
        Err(e) if e.kind() == io::ErrorKind::NotFound => target.to_path_buf(),
        Err(e) => return Err(e),
    };
    if resolved.file_name().is_none() {
        return Err(io::Error::other("target must name a file"));
    }
    let staged = resolved.with_file_name(format!(
        ".spx-{}-{}.staging",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    stage(&resolved, &staged, bytes)
}

fn stage(target: &Path, staged: &Path, bytes: &[u8]) -> io::Result<()> {
    if target == staged {
        return Err(io::Error::other("stage aliases target"));
    }
    let original = match fs::symlink_metadata(target) {
        Ok(meta) => {
            inspect(&meta)?;
            Some(meta)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(staged)?;
    let write = (move || {
        #[cfg(unix)]
        if let Some(old) = original.as_ref() {
            use std::os::unix::fs::MetadataExt;
            let new = file.metadata()?;
            if (old.uid(), old.gid()) != (new.uid(), new.gid()) {
                return Err(io::Error::other("cannot preserve file owner and group"));
            }
        }
        file.write_all(bytes)?;
        if let Some(old) = original.as_ref() {
            file.set_permissions(old.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        if let Some(old) = original {
            let current = fs::symlink_metadata(target)?;
            inspect(&current)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if (old.dev(), old.ino(), old.uid(), old.gid(), old.mode())
                    != (
                        current.dev(),
                        current.ino(),
                        current.uid(),
                        current.gid(),
                        current.mode(),
                    )
                {
                    return Err(io::Error::other("replacement target changed"));
                }
            }
            #[cfg(not(unix))]
            let _ = old;
        }
        fs::rename(staged, target)
    })();
    if write.is_err() {
        let _ = fs::remove_file(staged);
    }
    write
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fmt_staging_leaves_collisions_and_cleans_failed_renames() {
        let root = std::env::temp_dir().join(format!("spx-fmt-stage-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let other = root.join("other");
        fs::write(&other, b"unrelated").unwrap();
        let target = root.join("target");
        fs::write(&target, b"before").unwrap();
        assert_eq!(
            stage(&target, &other, b"after").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&target).unwrap(), b"before");
        assert_eq!(fs::read(&other).unwrap(), b"unrelated");
        let sibling = root.join("sibling");
        assert!(stage(&root.join("missing/target"), &sibling, b"after").is_err());
        assert!(!sibling.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
