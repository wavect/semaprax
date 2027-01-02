//! Deny-by-default directory allowlist for the reads of one invocation
//! (`docs/HOSTED-COMMAND-BUDGETS-V1.md`).
//!
//! Every allowed directory is opened once, component by component and without
//! following links, before the program runs. A path selects a directory by
//! whole components and is then resolved from that retained handle, so no
//! pathname is checked and opened again later.
use std::path::Path;

use super::{
    validate_path, FileAccess, FileFailure, FileProvider, MAX_OPERATIONS, MAX_TEXT_FILE_BYTES,
    MAX_TOTAL_BYTES,
};
use crate::interpreter::command_journal::CommandJournal;

#[cfg(unix)]
pub(super) type Directory = super::ScopedFileProvider;
/// Without descriptor-relative opens no allowlist can be built at all.
#[cfg(not(unix))]
pub(super) type Directory = super::DeniedFileProvider;

pub const MAX_ALLOWED_DIRECTORIES: usize = 64;

/// Why a read was refused. The reason never depends on a file outside the
/// allowlist: nothing outside it is ever inspected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileReadDenial {
    /// Outside every allowed directory, outside the path grammar, through a
    /// link, or not a regular file.
    Scope,
    Operations,
    Bytes,
}

pub struct FileReadAllowlist {
    /// No directory is held in a replay.
    directories: Vec<(Vec<u8>, Option<Directory>)>,
    journal: Option<CommandJournal>,
    max_reads: usize,
    max_bytes: usize,
    reads: usize,
    bytes: usize,
    denial: Option<FileReadDenial>,
}

impl FileReadAllowlist {
    /// Check an allowlist without touching the filesystem.
    pub fn validate(
        directories: &[String],
        max_reads: usize,
        max_bytes: usize,
    ) -> Result<(), FileFailure> {
        if directories.len() > MAX_ALLOWED_DIRECTORIES
            || max_reads > MAX_OPERATIONS
            || max_bytes > MAX_TOTAL_BYTES
        {
            return Err(FileFailure::CapacityExceeded);
        }
        for (index, directory) in directories.iter().enumerate() {
            validate_path(directory.as_bytes())?;
            if directories[..index].contains(directory) {
                return Err(FileFailure::AlreadyExists);
            }
        }
        Ok(())
    }

    /// Open `directories`, spelled in the provider path grammar, below `root`.
    /// Pass `.` to hold the working directory itself, without a second lookup
    /// of its pathname.
    pub fn open(
        root: &Path,
        directories: &[String],
        max_reads: usize,
        max_bytes: usize,
    ) -> Result<Self, FileFailure> {
        Self::validate(directories, max_reads, max_bytes)?;
        let held = open_directories(root, directories, FileAccess::ReadOnly)?;
        Ok(Self::new(directories, held, max_reads, max_bytes))
    }

    /// The same names and limits without any host access. Every admitted read
    /// takes its answer from the journal that `follow` attaches.
    pub fn replay(
        directories: &[String],
        max_reads: usize,
        max_bytes: usize,
    ) -> Result<Self, FileFailure> {
        Self::validate(directories, max_reads, max_bytes)?;
        let held = directories.iter().map(|_| None).collect();
        Ok(Self::new(directories, held, max_reads, max_bytes))
    }

    fn new(
        names: &[String],
        held: Vec<Option<Directory>>,
        max_reads: usize,
        max_bytes: usize,
    ) -> Self {
        let names = names.iter().map(|name| name.as_bytes().to_vec());
        Self {
            directories: names.zip(held).collect(),
            journal: None,
            max_reads,
            max_bytes,
            reads: 0,
            bytes: 0,
            denial: None,
        }
    }

    pub(crate) fn follow(&mut self, journal: CommandJournal) {
        self.journal = Some(journal);
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn denial(&self) -> Option<FileReadDenial> {
        self.denial
    }

    /// Record a path that the evaluator or a compiled guest refused before
    /// calling the provider.
    pub fn deny_path(&mut self) {
        self.note_denial(FileReadDenial::Scope);
    }

    fn note_denial(&mut self, reason: FileReadDenial) {
        self.denial.get_or_insert(reason);
        if let Some(journal) = &self.journal {
            journal.deny_attempt();
        }
    }

    /// The first denial is sticky, and a denied operation charges nothing.
    fn deny<T>(&mut self, reason: FileReadDenial) -> Result<T, FileFailure> {
        self.note_denial(reason);
        Err(FileFailure::AuthorityDenied)
    }
}

#[cfg(unix)]
pub(super) fn open_directories(
    root: &Path,
    directories: &[String],
    access: FileAccess,
) -> Result<Vec<Option<Directory>>, FileFailure> {
    let root = Directory::open_scope_root(root, access)?;
    directories
        .iter()
        .map(|name| root.subdirectory(name.as_bytes()).map(Some))
        .collect()
}

#[cfg(not(unix))]
pub(super) fn open_directories(
    _: &Path,
    _: &[String],
    _: FileAccess,
) -> Result<Vec<Option<Directory>>, FileFailure> {
    Err(FileFailure::AuthorityDenied)
}

impl FileProvider for FileReadAllowlist {
    fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        if self.denial.is_some() {
            return Err(FileFailure::AuthorityDenied);
        }
        if self.reads >= self.max_reads {
            return self.deny(FileReadDenial::Operations);
        }
        if validate_path(path).is_err() {
            return self.deny(FileReadDenial::Scope);
        }
        let selected = self
            .directories
            .iter_mut()
            .filter_map(|(name, directory)| {
                let rest = path.strip_prefix(name.as_slice())?.strip_prefix(b"/")?;
                Some((name.len(), rest, directory))
            })
            .max_by_key(|(length, ..)| *length);
        let Some((_, rest, directory)) = selected else {
            return self.deny(FileReadDenial::Scope);
        };
        if max > MAX_TEXT_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let limit = max.min(self.max_bytes - self.bytes);
        let mut read = || match directory {
            Some(directory) => directory.read(rest, limit),
            None => Err(FileFailure::AuthorityDenied),
        };
        let result = match &self.journal {
            Some(journal) => journal.file_read(path, limit, read),
            None => read(),
        };
        match &result {
            Err(FileFailure::InvalidFileType) => return self.deny(FileReadDenial::Scope),
            Err(FileFailure::CapacityExceeded) if limit < max => {
                return self.deny(FileReadDenial::Bytes);
            }
            Ok(bytes) => self.bytes += bytes.len(),
            Err(_) => {}
        }
        self.reads += 1;
        result
    }

    fn write_new(&mut self, _: &[u8], _: &[u8]) -> Result<usize, FileFailure> {
        self.deny(FileReadDenial::Scope)
    }

    fn stat(&mut self, _: &[u8]) -> Result<super::FileMetadata, FileFailure> {
        self.deny(FileReadDenial::Scope)
    }

    fn list_checked(&mut self, _: &[u8], _: usize) -> Result<Option<Vec<u8>>, FileFailure> {
        self.deny(FileReadDenial::Scope)
    }

    fn list(&mut self, _: &[u8], _: usize) -> Result<Vec<u8>, FileFailure> {
        self.deny(FileReadDenial::Scope)
    }
}
