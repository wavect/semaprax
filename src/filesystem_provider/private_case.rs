//! One explicitly granted, private Unix test directory. Retained descriptors
//! keep reads on the files created by this invocation even after a rename.
use super::{validate_path, FileFailure, FileProvider, MAX_FILE_BYTES, MAX_TEXT_FILE_BYTES};
use rustix::fs::{self, AtFlags, Mode, OFlags};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static NEXT: AtomicU64 = AtomicU64::new(0);
const MAX_FILES: usize = 32;
const MAX_BYTES: usize = 1_048_576;

pub struct PrivateCaseFiles {
    parent: OwnedFd,
    child: String,
    root: OwnedFd,
    files: BTreeMap<Vec<u8>, File>,
    bytes: usize,
    read: bool,
    write: bool,
    deadline: Option<Instant>,
    cleaned: bool,
}

fn io<T>(result: rustix::io::Result<T>) -> Result<T, FileFailure> {
    result.map_err(|_| FileFailure::IoFailure)
}

impl PrivateCaseFiles {
    pub fn create(parent: &Path, read: bool, write: bool) -> Result<Self, FileFailure> {
        if !parent.is_absolute() || (!read && !write) {
            return Err(FileFailure::InvalidPath);
        }
        if std::fs::canonicalize(parent).map_err(|_| FileFailure::IoFailure)? != parent {
            return Err(FileFailure::AuthorityDenied);
        }
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let parent = io(fs::open(parent, flags, Mode::empty()))?;
        let meta = io(fs::fstat(&parent))?;
        if meta.st_mode & 0o077 != 0 || meta.st_uid != rustix::process::geteuid().as_raw() {
            return Err(FileFailure::AuthorityDenied);
        }
        for _ in 0..128 {
            let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
            let child = format!(".semaprax-case-{}-{nonce}", std::process::id());
            match fs::mkdirat(&parent, child.as_str(), Mode::RWXU) {
                Ok(()) => (),
                Err(rustix::io::Errno::EXIST) => continue,
                Err(_) => return Err(FileFailure::IoFailure),
            }
            let root = io(fs::openat(&parent, child.as_str(), flags, Mode::empty())).inspect_err(
                |_| {
                    let _ = fs::unlinkat(&parent, child.as_str(), AtFlags::REMOVEDIR);
                },
            )?;
            return Ok(Self {
                parent,
                child,
                root,
                files: BTreeMap::new(),
                bytes: 0,
                read,
                write,
                deadline: None,
                cleaned: false,
            });
        }
        Err(FileFailure::IoFailure)
    }

    pub fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = Some(deadline);
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    fn check(&self, path: &[u8], allowed: bool) -> Result<(), FileFailure> {
        if self.deadline.is_some_and(|t| Instant::now() >= t) {
            return Err(FileFailure::IoFailure);
        }
        if !allowed {
            return Err(FileFailure::AuthorityDenied);
        }
        validate_path(path)?;
        if path.contains(&b'/') {
            return Err(FileFailure::InvalidPath);
        }
        Ok(())
    }

    fn remove_known(&mut self) -> Result<(), FileFailure> {
        self.cleaned = true;
        for (name, file) in &self.files {
            let name = OsStr::from_bytes(name);
            let item = io(fs::statat(&self.root, name, AtFlags::SYMLINK_NOFOLLOW))?;
            let held = io(fs::fstat(file))?;
            if item.st_dev != held.st_dev || item.st_ino != held.st_ino || item.st_nlink != 1 {
                return Err(FileFailure::AuthorityDenied);
            }
            io(fs::unlinkat(&self.root, name, AtFlags::empty()))?;
        }
        let item = io(fs::statat(
            &self.parent,
            self.child.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        ))?;
        let held = io(fs::fstat(&self.root))?;
        if item.st_dev != held.st_dev || item.st_ino != held.st_ino {
            return Err(FileFailure::AuthorityDenied);
        }
        io(fs::unlinkat(
            &self.parent,
            self.child.as_str(),
            AtFlags::REMOVEDIR,
        ))
    }

    pub fn cleanup(mut self) -> Result<(), FileFailure> {
        self.remove_known()
    }
}

impl FileProvider for PrivateCaseFiles {
    fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        self.check(path, self.read)?;
        if max > MAX_TEXT_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let file = self.files.get_mut(path).ok_or(FileFailure::NotFound)?;
        file.rewind().map_err(|_| FileFailure::IoFailure)?;
        let mut bytes = Vec::new();
        file.take((max + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| FileFailure::IoFailure)?;
        if bytes.len() > max {
            return Err(FileFailure::CapacityExceeded);
        }
        Ok(bytes)
    }

    fn write_new(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        self.check(path, self.write)?;
        if self.files.contains_key(path) {
            return Err(FileFailure::AlreadyExists);
        }
        if self.files.len() >= MAX_FILES
            || data.len() > MAX_FILE_BYTES
            || data.len() > MAX_BYTES - self.bytes
        {
            return Err(FileFailure::CapacityExceeded);
        }
        let flags = if self.read {
            OFlags::RDWR
        } else {
            OFlags::WRONLY
        };
        let fd = io(fs::openat(
            &self.root,
            OsStr::from_bytes(path),
            flags | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ))?;
        self.bytes += data.len();
        // Keep the handle even if the write fails partway through.
        let file = self
            .files
            .entry(path.to_vec())
            .or_insert_with(|| File::from(fd));
        file.write_all(data).map_err(|_| FileFailure::IoFailure)?;
        Ok(data.len())
    }
}

impl Drop for PrivateCaseFiles {
    fn drop(&mut self) {
        if !self.cleaned {
            let _ = self.remove_known();
        }
    }
}
