use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fs::{self, FileType, Mode, OFlags};

use super::{
    validate_path, CheckedAtomicWriteOutcome, FileAccess, FileFailure, FileKind, FileMetadata,
    FileProvider, MAX_FILE_BYTES, MAX_TEXT_FILE_BYTES,
};

static NEXT_ATOMIC_TEMP: AtomicU64 = AtomicU64::new(0);
const ATOMIC_TEMP_ATTEMPTS: usize = 64;

/// A retained directory descriptor is the authority root. Every relative path
/// component is opened through a retained parent descriptor without following
/// symlinks. Renaming the caller's root pathname does not redirect this scope.
/// Read/write operations close their transient descriptors on every exit.
pub struct ScopedFileProvider {
    root: OwnedFd,
    listing_root: ListingRoot,
    access: FileAccess,
    /// Whether `write_atomic` gives the new file the permission bits of the
    /// regular file it replaces. Without it every written file has 0600.
    keep_mode: bool,
}

// A removed directory on APFS may still report two links and open ".".
// Recheck the granted name for checked listings only. A matching name is
// never used for dispatch: all operations stay on the original descriptor.
enum ListingRoot {
    Absolute(std::path::PathBuf),
    Child(OwnedFd, Vec<u8>),
    Unnamed,
}

impl ScopedFileProvider {
    pub fn open(root: impl AsRef<Path>, access: FileAccess) -> Result<Self, FileFailure> {
        let root = root.as_ref();
        if !root.is_absolute() {
            return Err(FileFailure::InvalidPath);
        }
        let held = fs::open(root, directory_flags(), Mode::empty()).map_err(io_failure)?;
        Ok(Self {
            root: held,
            listing_root: ListingRoot::Absolute(root.to_owned()),
            access,
            keep_mode: false,
        })
    }

    /// The directory a person names on the command of a single-file run
    /// (`source_grants`): its path is resolved once, as a shell resolves it,
    /// links included, and the descriptor is the scope from then on.
    pub fn open_named(root: &Path, access: FileAccess) -> Result<Self, FileFailure> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NONBLOCK;
        let held = fs::open(root, flags, Mode::empty()).map_err(io_failure)?;
        Ok(Self {
            root: held,
            listing_root: if root.is_absolute() {
                ListingRoot::Absolute(root.to_owned())
            } else {
                ListingRoot::Unnamed
            },
            access,
            keep_mode: true,
        })
    }

    /// A root for an allowlist. Unlike `open` this admits `.`, which holds the
    /// working directory without resolving its pathname again.
    pub(super) fn open_scope_root(root: &Path, access: FileAccess) -> Result<Self, FileFailure> {
        let root = fs::open(root, directory_flags(), Mode::empty()).map_err(io_failure)?;
        Ok(Self {
            root,
            listing_root: ListingRoot::Unnamed,
            access,
            keep_mode: false,
        })
    }

    /// Check that a new file could be created here, without creating anything.
    pub(super) fn admit_new(&self, path: &[u8]) -> Result<OwnedFd, FileFailure> {
        if self.access == FileAccess::ReadOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        let (parent, name) = self.parent(path)?;
        match fs::statat(
            &parent,
            OsStr::from_bytes(&name),
            fs::AtFlags::SYMLINK_NOFOLLOW,
        ) {
            Ok(metadata) => match FileType::from_raw_mode(metadata.st_mode) {
                FileType::RegularFile | FileType::Directory => Err(FileFailure::AlreadyExists),
                _ => Err(FileFailure::InvalidFileType),
            },
            Err(rustix::io::Errno::NOENT) => Ok(parent),
            Err(error) => Err(io_failure(error)),
        }
    }

    /// Create a file whose name appears only with its complete contents. The
    /// bytes go to a temporary file in the same directory, and a hard link
    /// then adds the final name, which fails if anything has that name.
    pub(super) fn publish_new(
        &self,
        path: &[u8],
        data: &[u8],
        held_parent: &OwnedFd,
    ) -> Result<(), FileFailure> {
        if self.access == FileAccess::ReadOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        if data.len() > MAX_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let (parent, name) = self.parent(path)?;
        let metadata = fs::fstat(&parent).map_err(io_failure)?;
        let held = fs::fstat(held_parent).map_err(io_failure)?;
        if metadata.st_dev != held.st_dev || metadata.st_ino != held.st_ino {
            return Err(FileFailure::AlreadyExists);
        }
        for _ in 0..ATOMIC_TEMP_ATTEMPTS {
            let temporary = format!(
                ".semaprax-atomic-{}-{}",
                std::process::id(),
                NEXT_ATOMIC_TEMP.fetch_add(1, Ordering::Relaxed)
            );
            if temporary.as_bytes() == name {
                continue;
            }
            let file = match fs::openat(
                &parent,
                OsStr::new(&temporary),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            ) {
                Ok(file) => file,
                Err(rustix::io::Errno::EXIST) => continue,
                Err(error) => return Err(io_failure(error)),
            };
            let result = std::fs::File::from(file)
                .write_all(data)
                .map_err(|_| FileFailure::IoFailure)
                .and_then(|()| {
                    fs::linkat(
                        &parent,
                        OsStr::new(&temporary),
                        &parent,
                        OsStr::from_bytes(&name),
                        fs::AtFlags::empty(),
                    )
                    .map_err(io_failure)
                });
            let _ = fs::unlinkat(&parent, OsStr::new(&temporary), fs::AtFlags::empty());
            return result;
        }
        Err(FileFailure::IoFailure)
    }

    /// A narrower scope below this one, opened without following links.
    pub(super) fn subdirectory(&self, path: &[u8]) -> Result<Self, FileFailure> {
        let (parent, name) = self.parent(path)?;
        let root = fs::openat(
            &parent,
            OsStr::from_bytes(&name),
            directory_flags(),
            Mode::empty(),
        )
        .map_err(io_failure)?;
        Ok(Self {
            root,
            listing_root: ListingRoot::Child(parent, name),
            access: self.access,
            keep_mode: self.keep_mode,
        })
    }

    fn parent(&self, path: &[u8]) -> Result<(OwnedFd, Vec<u8>), FileFailure> {
        validate_path(path)?;
        let mut parts = path.split(|byte| *byte == b'/').peekable();
        let mut parent = rustix::io::dup(&self.root).map_err(io_failure)?;
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return Ok((parent, part.to_vec()));
            }
            parent = fs::openat(
                &parent,
                OsStr::from_bytes(part),
                directory_flags(),
                Mode::empty(),
            )
            .map_err(io_failure)?;
        }
        Err(FileFailure::InvalidPath)
    }
}

impl FileProvider for ScopedFileProvider {
    fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        validate_path(path)?;
        if self.access == FileAccess::WriteOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        if max > MAX_TEXT_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let (parent, name) = self.parent(path)?;
        let file = fs::openat(
            &parent,
            OsStr::from_bytes(&name),
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(io_failure)?;
        let metadata = fs::fstat(&file).map_err(io_failure)?;
        if FileType::from_raw_mode(metadata.st_mode) != FileType::RegularFile {
            return Err(FileFailure::InvalidFileType);
        }
        let mut bytes = Vec::new();
        std::fs::File::from(file)
            .take((max + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| FileFailure::IoFailure)?;
        if bytes.len() > max {
            return Err(FileFailure::CapacityExceeded);
        }
        Ok(bytes)
    }

    fn write_new(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        validate_path(path)?;
        if self.access == FileAccess::ReadOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        if data.len() > MAX_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let (parent, name) = self.parent(path)?;
        let file = fs::openat(
            &parent,
            OsStr::from_bytes(&name),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(io_failure)?;
        // The name is create-new and no existing object is ever overwritten.
        // A failed physical write may leave a partial newly created file; a
        // later language failure cannot retract the published filesystem name.
        std::fs::File::from(file)
            .write_all(data)
            .map_err(|_| FileFailure::IoFailure)?;
        Ok(data.len())
    }

    fn stat(&mut self, path: &[u8]) -> Result<FileMetadata, FileFailure> {
        if self.access == FileAccess::WriteOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        if path.is_empty() {
            return Ok(FileMetadata {
                kind: FileKind::Directory,
                size: 0,
            });
        }
        let (parent, name) = self.parent(path)?;
        let metadata = fs::statat(
            &parent,
            OsStr::from_bytes(&name),
            fs::AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(io_failure)?;
        match FileType::from_raw_mode(metadata.st_mode) {
            FileType::RegularFile => {
                let size =
                    u64::try_from(metadata.st_size).map_err(|_| FileFailure::CapacityExceeded)?;
                if size > u64::MAX / 4 {
                    return Err(FileFailure::CapacityExceeded);
                }
                Ok(FileMetadata {
                    kind: FileKind::File,
                    size,
                })
            }
            FileType::Directory => Ok(FileMetadata {
                kind: FileKind::Directory,
                size: 0,
            }),
            _ => Err(FileFailure::InvalidFileType),
        }
    }

    fn list(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        if self.access == FileAccess::WriteOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        if !path.is_empty() {
            validate_path(path)?;
        }
        if max > MAX_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let directory = if path.is_empty() {
            rustix::io::dup(&self.root).map_err(io_failure)?
        } else {
            let (parent, name) = self.parent(path)?;
            fs::openat(
                &parent,
                OsStr::from_bytes(&name),
                directory_flags(),
                Mode::empty(),
            )
            .map_err(io_failure)?
        };
        list_directory(&directory, max)
    }

    fn list_checked(&mut self, path: &[u8], max: usize) -> Result<Option<Vec<u8>>, FileFailure> {
        if self.access == FileAccess::WriteOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        if !path.is_empty() {
            validate_path(path)?;
        }
        if max > MAX_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        self.ensure_listing_root(&self.root)?;
        let mut directory = rustix::io::dup(&self.root).map_err(io_failure)?;
        if !path.is_empty() {
            for part in path.split(|byte| *byte == b'/') {
                // Only open directories. Classify NOTDIR after the failed open,
                // without following a link or reopening the entry.
                directory = match fs::openat(
                    &directory,
                    OsStr::from_bytes(part),
                    directory_flags(),
                    Mode::empty(),
                ) {
                    Ok(fd) => fd,
                    Err(rustix::io::Errno::NOENT) => {
                        self.ensure_listing_root(&directory)?;
                        return Ok(None);
                    }
                    Err(error @ (rustix::io::Errno::NOTDIR | rustix::io::Errno::ACCESS)) => {
                        let metadata = fs::statat(
                            &directory,
                            OsStr::from_bytes(part),
                            fs::AtFlags::SYMLINK_NOFOLLOW,
                        )
                        .map_err(io_failure)?;
                        // A policy or sandbox can also return EACCES. Only
                        // recover a directory with no read bits set, or a
                        // positively identified regular file after NOTDIR.
                        let kind = FileType::from_raw_mode(metadata.st_mode);
                        if error == rustix::io::Errno::ACCESS {
                            if kind != FileType::Directory || metadata.st_mode & 0o444 != 0 {
                                return Err(FileFailure::AuthorityDenied);
                            }
                        } else if kind != FileType::RegularFile {
                            return Err(FileFailure::InvalidFileType);
                        }
                        self.ensure_listing_root(&directory)?;
                        return Ok(None);
                    }
                    Err(error) => return Err(io_failure(error)),
                };
            }
        }
        let bytes = list_directory(&directory, max)?;
        self.ensure_listing_root(&directory)?;
        Ok(Some(bytes))
    }

    fn create_dir(&mut self, path: &[u8]) -> Result<usize, FileFailure> {
        if self.access == FileAccess::ReadOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        let (parent, name) = self.parent(path)?;
        fs::mkdirat(
            &parent,
            OsStr::from_bytes(&name),
            Mode::RUSR | Mode::WUSR | Mode::XUSR,
        )
        .map_err(io_failure)?;
        Ok(0)
    }

    fn remove(&mut self, path: &[u8]) -> Result<usize, FileFailure> {
        if self.access == FileAccess::ReadOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        let (parent, name) = self.parent(path)?;
        let metadata = fs::statat(
            &parent,
            OsStr::from_bytes(&name),
            fs::AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(io_failure)?;
        let flags = match FileType::from_raw_mode(metadata.st_mode) {
            FileType::Directory => fs::AtFlags::REMOVEDIR,
            FileType::RegularFile => fs::AtFlags::empty(),
            _ => return Err(FileFailure::InvalidFileType),
        };
        fs::unlinkat(&parent, OsStr::from_bytes(&name), flags).map_err(io_failure)?;
        Ok(0)
    }

    fn write_atomic(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        if self.access == FileAccess::ReadOnly {
            return Err(FileFailure::AuthorityDenied);
        }
        validate_path(path)?;
        if data.len() > MAX_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let (parent, name) = self.parent(path)?;
        // The permission bits of a file that is replaced, without set-id bits.
        let replaced = match fs::statat(
            &parent,
            OsStr::from_bytes(&name),
            fs::AtFlags::SYMLINK_NOFOLLOW,
        ) {
            Ok(metadata) if FileType::from_raw_mode(metadata.st_mode) == FileType::RegularFile => {
                Some(Mode::from_raw_mode(metadata.st_mode) & (Mode::RWXU | Mode::RWXG | Mode::RWXO))
            }
            Ok(_) => return Err(FileFailure::InvalidFileType),
            Err(rustix::io::Errno::NOENT) => None,
            Err(error) => return Err(io_failure(error)),
        };
        let mut temporary = None;
        let mut file = None;
        for _ in 0..ATOMIC_TEMP_ATTEMPTS {
            let candidate = format!(
                ".semaprax-atomic-{}-{}",
                std::process::id(),
                NEXT_ATOMIC_TEMP.fetch_add(1, Ordering::Relaxed)
            );
            if candidate.as_bytes() == name {
                continue;
            }
            match fs::openat(
                &parent,
                OsStr::new(&candidate),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            ) {
                Ok(opened) => {
                    temporary = Some(candidate);
                    file = Some(opened);
                    break;
                }
                Err(rustix::io::Errno::EXIST) => continue,
                Err(error) => return Err(io_failure(error)),
            }
        }
        let temp = temporary.ok_or(FileFailure::IoFailure)?;
        let file = file.expect("atomic temporary file accompanies its name");
        let moded = match replaced {
            Some(mode) if self.keep_mode => fs::fchmod(&file, mode).is_ok(),
            _ => true,
        };
        let written = std::fs::File::from(file).write_all(data);
        if !moded || written.is_err() {
            let _ = fs::unlinkat(&parent, OsStr::new(&temp), fs::AtFlags::empty());
            return Err(FileFailure::IoFailure);
        }
        if let Err(error) = fs::renameat(
            &parent,
            OsStr::new(&temp),
            &parent,
            OsStr::from_bytes(&name),
        ) {
            let _ = fs::unlinkat(&parent, OsStr::new(&temp), fs::AtFlags::empty());
            return Err(io_failure(error));
        }
        Ok(data.len())
    }

    fn write_atomic_checked(
        &mut self,
        path: &[u8],
        data: &[u8],
    ) -> Result<CheckedAtomicWriteOutcome, FileFailure> {
        if self.access == FileAccess::ReadOnly
            || validate_path(path).is_err()
            || data.len() > MAX_FILE_BYTES
        {
            return Ok(CheckedAtomicWriteOutcome::NotPublished);
        }
        let (parent, name) = match self.parent(path) {
            Ok(value) => value,
            Err(_) => return Ok(CheckedAtomicWriteOutcome::NotPublished),
        };
        match fs::statat(
            &parent,
            OsStr::from_bytes(&name),
            fs::AtFlags::SYMLINK_NOFOLLOW,
        ) {
            Ok(metadata) if FileType::from_raw_mode(metadata.st_mode) == FileType::RegularFile => {}
            Err(rustix::io::Errno::NOENT) => {}
            Ok(_) => return Ok(CheckedAtomicWriteOutcome::NotPublished),
            Err(_) => return Ok(CheckedAtomicWriteOutcome::NotPublished),
        }
        let mut temporary = None;
        let mut file = None;
        for _ in 0..ATOMIC_TEMP_ATTEMPTS {
            let candidate = format!(
                ".semaprax-atomic-{}-{}",
                std::process::id(),
                NEXT_ATOMIC_TEMP.fetch_add(1, Ordering::Relaxed)
            );
            if candidate.as_bytes() == name {
                continue;
            }
            match fs::openat(
                &parent,
                OsStr::new(&candidate),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            ) {
                Ok(opened) => {
                    temporary = Some(candidate);
                    file = Some(opened);
                    break;
                }
                Err(rustix::io::Errno::EXIST) => continue,
                Err(_) => return Ok(CheckedAtomicWriteOutcome::NotPublished),
            }
        }
        let Some(temp) = temporary else {
            return Ok(CheckedAtomicWriteOutcome::NotPublished);
        };
        let Some(file) = file else {
            return Err(FileFailure::IoFailure);
        };
        if std::fs::File::from(file).write_all(data).is_err() {
            let _ = fs::unlinkat(&parent, OsStr::new(&temp), fs::AtFlags::empty());
            return Ok(CheckedAtomicWriteOutcome::NotPublished);
        }
        match fs::renameat(
            &parent,
            OsStr::new(&temp),
            &parent,
            OsStr::from_bytes(&name),
        ) {
            Ok(()) => Ok(CheckedAtomicWriteOutcome::Published),
            Err(rustix::io::Errno::IO) => {
                let _ = fs::unlinkat(&parent, OsStr::new(&temp), fs::AtFlags::empty());
                Ok(CheckedAtomicWriteOutcome::Uncertain)
            }
            Err(_) => {
                let _ = fs::unlinkat(&parent, OsStr::new(&temp), fs::AtFlags::empty());
                Ok(CheckedAtomicWriteOutcome::NotPublished)
            }
        }
    }
}

impl ScopedFileProvider {
    fn ensure_listing_root(&self, directory: &OwnedFd) -> Result<(), FileFailure> {
        let held = fs::fstat(&self.root).map_err(io_failure)?;
        let named = match &self.listing_root {
            ListingRoot::Absolute(path) => {
                fs::statat(&self.root, path.as_path(), fs::AtFlags::SYMLINK_NOFOLLOW)
            }
            ListingRoot::Child(parent, name) => fs::statat(
                parent,
                OsStr::from_bytes(name),
                fs::AtFlags::SYMLINK_NOFOLLOW,
            ),
            ListingRoot::Unnamed => return Err(FileFailure::AuthorityDenied),
        }
        .map_err(|_| FileFailure::IoFailure)?;
        if held.st_dev != named.st_dev
            || held.st_ino != named.st_ino
            || held.st_nlink == 0
            || fs::fstat(directory).map_err(io_failure)?.st_nlink == 0
        {
            return Err(FileFailure::IoFailure);
        }
        Ok(())
    }
}

fn directory_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK
}

fn io_failure(error: rustix::io::Errno) -> FileFailure {
    match error {
        rustix::io::Errno::NOENT => FileFailure::NotFound,
        rustix::io::Errno::EXIST => FileFailure::AlreadyExists,
        rustix::io::Errno::ACCESS | rustix::io::Errno::PERM => FileFailure::AuthorityDenied,
        rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR => FileFailure::InvalidFileType,
        _ => FileFailure::IoFailure,
    }
}

fn list_directory(directory: &OwnedFd, max: usize) -> Result<Vec<u8>, FileFailure> {
    let mut directory = fs::Dir::read_from(directory).map_err(io_failure)?;
    let mut names = Vec::new();
    while let Some(entry) = directory.read() {
        let entry = entry.map_err(io_failure)?;
        let name = entry.file_name().to_bytes();
        if name == b"." || name == b".." {
            continue;
        }
        if name.is_empty() || name.contains(&0) || name.contains(&b'/') {
            return Err(FileFailure::IoFailure);
        }
        if names.len() >= 1024 {
            return Err(FileFailure::CapacityExceeded);
        }
        names.push(name.to_vec());
    }
    names.sort();
    let mut out = Vec::new();
    for name in names {
        let next = out
            .len()
            .checked_add(name.len() + 1)
            .ok_or(FileFailure::CapacityExceeded)?;
        if next > max {
            return Err(FileFailure::CapacityExceeded);
        }
        out.extend_from_slice(&name);
        out.push(0);
    }
    Ok(out)
}
