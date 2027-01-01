//! Independent metadata, listing and single-write grants for one invocation
//! (`docs/HOSTED-COMMAND-BUDGETS-V1.md`).
//!
//! Each grant holds its own directories, opened before the program runs and
//! without following links. No grant implies another, and none of them reads
//! file contents. A write is only staged in memory while the program runs; the
//! host publishes it under its name after the whole command has settled.
use std::path::Path;

use super::allowlist::{open_directories, Directory};
use super::{
    validate_path, CheckedAtomicWriteOutcome, FileAccess, FileFailure, FileMetadata, FileProvider,
    FileReadAllowlist, MAX_FILE_BYTES,
};

/// One invocation publishes at most one file, so publication is all or nothing.
pub const MAX_STAGED_WRITES: usize = 1;

/// The operation that the evaluator is about to check and perform.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileOperation {
    Read,
    Stat,
    List,
    /// `file_write_new`, which never replaces a file.
    WriteNew,
    /// Every other write. No grant admits it.
    OtherWrite,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileUpdateReason {
    /// The operation has no grant.
    Ungranted,
    /// No grant can admit the operation on this route.
    Unsupported,
    /// Outside the granted directories, outside the path grammar, through a
    /// link, or a special file.
    Scope,
    Operations,
    Bytes,
    /// The destination or its directory changed after the write was staged.
    Conflict,
    /// The host could not publish the staged file.
    Publication,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileUpdateDenial {
    pub operation: FileOperation,
    pub reason: FileUpdateReason,
}

/// The directories and budgets of one grant. `max_bytes` counts returned
/// listing bytes or staged file bytes, and must be zero for metadata.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FileGrant {
    pub directories: Vec<String>,
    pub max_calls: usize,
    pub max_bytes: usize,
}

/// An absent grant denies its operation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FileUpdateSpec {
    pub stat: Option<FileGrant>,
    pub list: Option<FileGrant>,
    pub write: Option<FileGrant>,
}

impl FileUpdateSpec {
    pub fn is_empty(&self) -> bool {
        self.stat.is_none() && self.list.is_none() && self.write.is_none()
    }

    /// Check every scope and bound without touching the filesystem.
    pub fn validate(&self) -> Result<(), FileFailure> {
        for grant in [&self.stat, &self.list, &self.write].into_iter().flatten() {
            FileReadAllowlist::validate(&grant.directories, grant.max_calls, grant.max_bytes)?;
        }
        if self.stat.as_ref().is_some_and(|grant| grant.max_bytes != 0)
            || self.write.as_ref().is_some_and(|grant| {
                grant.max_calls > MAX_STAGED_WRITES || grant.max_bytes > MAX_FILE_BYTES
            })
        {
            return Err(FileFailure::CapacityExceeded);
        }
        Ok(())
    }
}

/// Charged operations and bytes with their limits; all zero without a grant.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FileUsage {
    pub calls: usize,
    pub max_calls: usize,
    pub bytes: usize,
    pub max_bytes: usize,
}

struct Scope {
    directories: Vec<(Vec<u8>, Directory)>,
    usage: FileUsage,
}

impl Scope {
    fn open(root: &Path, grant: &FileGrant, access: FileAccess) -> Result<Self, FileFailure> {
        let held = open_directories(root, &grant.directories, access)?;
        let names = grant
            .directories
            .iter()
            .map(|name| name.as_bytes().to_vec());
        Ok(Self {
            directories: names.zip(held.into_iter().flatten()).collect(),
            usage: FileUsage {
                max_calls: grant.max_calls,
                max_bytes: grant.max_bytes,
                ..FileUsage::default()
            },
        })
    }

    /// The innermost granted directory of `path` and what follows it. Nothing
    /// follows when `path` names the directory itself, which `itself` admits.
    fn select<'p>(&self, path: &'p [u8], itself: bool) -> Option<(usize, &'p [u8])> {
        validate_path(path).ok()?;
        self.directories
            .iter()
            .enumerate()
            .filter_map(|(index, (name, _))| {
                let rest = path.strip_prefix(name.as_slice())?;
                if rest.is_empty() && itself {
                    return Some((name.len(), index, rest));
                }
                Some((name.len(), index, rest.strip_prefix(b"/")?))
            })
            .max_by_key(|(length, ..)| *length)
            .map(|(_, index, rest)| (index, rest))
    }
}

#[cfg(unix)]
type StagedParent = std::os::fd::OwnedFd;
#[cfg(not(unix))]
type StagedParent = ();

struct Staged {
    directory: usize,
    path: Vec<u8>,
    data: Vec<u8>,
    parent: StagedParent,
}

pub struct FileUpdates {
    stat: Option<Scope>,
    list: Option<Scope>,
    write: Option<Scope>,
    attempted: Option<FileOperation>,
    denial: Option<FileUpdateDenial>,
    staged: Option<Staged>,
    published: bool,
}

impl FileUpdates {
    /// Open every granted directory below `root`; `.` holds the working
    /// directory itself. Hosts without directory-relative opens refuse here.
    pub fn open(root: &Path, spec: &FileUpdateSpec) -> Result<Self, FileFailure> {
        spec.validate()?;
        let open = |grant: &Option<FileGrant>, access| {
            grant
                .as_ref()
                .map(|grant| Scope::open(root, grant, access))
                .transpose()
        };
        Ok(Self {
            stat: open(&spec.stat, FileAccess::ReadOnly)?,
            list: open(&spec.list, FileAccess::ReadOnly)?,
            write: open(&spec.write, FileAccess::WriteOnly)?,
            attempted: None,
            denial: None,
            staged: None,
            published: false,
        })
    }

    pub fn denial(&self) -> Option<FileUpdateDenial> {
        self.denial
    }

    pub fn usage(&self, operation: FileOperation) -> FileUsage {
        self.scope(operation)
            .map_or_else(FileUsage::default, |scope| scope.usage)
    }

    /// Whether the staged file exists under its final name.
    pub fn published(&self) -> bool {
        self.published
    }

    pub(crate) fn inspects(&self) -> bool {
        self.stat.is_some() || self.list.is_some()
    }

    pub(crate) fn writes(&self) -> bool {
        self.write.is_some()
    }

    /// End the invocation. Only a successful command passes `publish`, and a
    /// refused operation prevents publication in any case. False means that a
    /// staged file was due and is not confirmed to exist.
    pub fn finish(&mut self, publish: bool) -> bool {
        let staged = self.staged.take();
        if !publish || self.denial.is_some() {
            return !publish;
        }
        let (Some(staged), Some(scope)) = (staged, &self.write) else {
            return true;
        };
        let directory = &scope.directories[staged.directory].1;
        let reason = match publish_new(directory, &staged.path, &staged.data, &staged.parent) {
            Ok(()) => {
                self.published = true;
                return true;
            }
            Err(
                FileFailure::AlreadyExists | FileFailure::NotFound | FileFailure::InvalidFileType,
            ) => FileUpdateReason::Conflict,
            Err(_) => FileUpdateReason::Publication,
        };
        self.note(FileOperation::WriteNew, reason);
        false
    }

    /// Classify a path that the evaluator refused before calling the provider.
    pub(crate) fn deny_path(&mut self, reads: Option<&mut FileReadAllowlist>) {
        match (self.attempted, reads) {
            (Some(FileOperation::Read), Some(reads)) => reads.deny_path(),
            (Some(operation), _) => {
                let reason = if self.scope(operation).is_some() {
                    FileUpdateReason::Scope
                } else {
                    FileUpdateReason::Ungranted
                };
                self.note(operation, reason);
            }
            (None, _) => {}
        }
    }

    fn scope(&self, operation: FileOperation) -> Option<&Scope> {
        match operation {
            FileOperation::Stat => self.stat.as_ref(),
            FileOperation::List => self.list.as_ref(),
            FileOperation::WriteNew => self.write.as_ref(),
            FileOperation::Read | FileOperation::OtherWrite => None,
        }
    }

    /// The first denial is sticky, and a denied operation charges nothing.
    fn note(&mut self, operation: FileOperation, reason: FileUpdateReason) {
        self.denial
            .get_or_insert(FileUpdateDenial { operation, reason });
    }

    fn deny<T>(
        &mut self,
        operation: FileOperation,
        reason: FileUpdateReason,
    ) -> Result<T, FileFailure> {
        self.note(operation, reason);
        Err(FileFailure::AuthorityDenied)
    }

    fn admit<'p>(
        &mut self,
        operation: FileOperation,
        path: &'p [u8],
    ) -> Result<(usize, &'p [u8]), FileFailure> {
        if self.denial.is_some() {
            return Err(FileFailure::AuthorityDenied);
        }
        let itself = operation != FileOperation::WriteNew;
        let admitted = match self.scope(operation) {
            None => Err(FileUpdateReason::Ungranted),
            Some(scope) if scope.usage.calls >= scope.usage.max_calls => {
                Err(FileUpdateReason::Operations)
            }
            Some(scope) => scope.select(path, itself).ok_or(FileUpdateReason::Scope),
        };
        admitted.or_else(|reason| self.deny(operation, reason))
    }
}

fn charge(scope: &mut Option<Scope>, bytes: usize) {
    if let Some(scope) = scope {
        scope.usage.calls += 1;
        scope.usage.bytes += bytes;
    }
}

#[cfg(unix)]
fn admit_new(directory: &Directory, path: &[u8]) -> Result<StagedParent, FileFailure> {
    directory.admit_new(path)
}

#[cfg(unix)]
fn publish_new(
    directory: &Directory,
    path: &[u8],
    data: &[u8],
    parent: &StagedParent,
) -> Result<(), FileFailure> {
    directory.publish_new(path, data, parent)
}

// No directory can be opened on these hosts, so neither is ever reached.
#[cfg(not(unix))]
fn admit_new(_: &Directory, _: &[u8]) -> Result<StagedParent, FileFailure> {
    Err(FileFailure::AuthorityDenied)
}

#[cfg(not(unix))]
fn publish_new(_: &Directory, _: &[u8], _: &[u8], _: &StagedParent) -> Result<(), FileFailure> {
    Err(FileFailure::AuthorityDenied)
}

impl FileProvider for FileUpdates {
    fn attempt(&mut self, operation: FileOperation) {
        self.attempted = Some(operation);
        if operation == FileOperation::OtherWrite {
            self.note(operation, FileUpdateReason::Unsupported);
        }
    }

    fn read(&mut self, _: &[u8], _: usize) -> Result<Vec<u8>, FileFailure> {
        self.deny(FileOperation::Read, FileUpdateReason::Ungranted)
    }

    fn stat(&mut self, path: &[u8]) -> Result<FileMetadata, FileFailure> {
        let (index, rest) = self.admit(FileOperation::Stat, path)?;
        let result = match &mut self.stat {
            Some(scope) => scope.directories[index].1.stat(rest),
            None => Err(FileFailure::AuthorityDenied),
        };
        if result == Err(FileFailure::InvalidFileType) {
            return self.deny(FileOperation::Stat, FileUpdateReason::Scope);
        }
        charge(&mut self.stat, 0);
        result
    }

    fn list(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        let (index, rest) = self.admit(FileOperation::List, path)?;
        if max > MAX_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let usage = self.usage(FileOperation::List);
        let limit = max.min(usage.max_bytes - usage.bytes);
        let result = match &mut self.list {
            Some(scope) => scope.directories[index].1.list(rest, limit),
            None => Err(FileFailure::AuthorityDenied),
        };
        match &result {
            Err(FileFailure::InvalidFileType) => {
                return self.deny(FileOperation::List, FileUpdateReason::Scope);
            }
            Err(FileFailure::CapacityExceeded) if limit < max => {
                return self.deny(FileOperation::List, FileUpdateReason::Bytes);
            }
            _ => {}
        }
        charge(&mut self.list, result.as_ref().map_or(0, Vec::len));
        result
    }

    fn list_checked(&mut self, path: &[u8], max: usize) -> Result<Option<Vec<u8>>, FileFailure> {
        let (index, rest) = self.admit(FileOperation::List, path)?;
        if max > MAX_FILE_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        let usage = self.usage(FileOperation::List);
        let limit = max.min(usage.max_bytes - usage.bytes);
        let result = match &mut self.list {
            Some(scope) => scope.directories[index].1.list_checked(rest, limit),
            None => Err(FileFailure::AuthorityDenied),
        };
        match &result {
            Err(FileFailure::InvalidFileType) => {
                return self.deny(FileOperation::List, FileUpdateReason::Scope);
            }
            Err(FileFailure::CapacityExceeded) if limit < max => {
                return self.deny(FileOperation::List, FileUpdateReason::Bytes);
            }
            _ => {}
        }
        charge(
            &mut self.list,
            result
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .map_or(0, Vec::len),
        );
        result
    }

    /// Stage one new file. Its name stays absent until `finish` publishes it.
    fn write_new(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        let (index, rest) = self.admit(FileOperation::WriteNew, path)?;
        let usage = self.usage(FileOperation::WriteNew);
        if data.len() > usage.max_bytes - usage.bytes {
            return self.deny(FileOperation::WriteNew, FileUpdateReason::Bytes);
        }
        let admitted = match &self.write {
            Some(scope) => admit_new(&scope.directories[index].1, rest),
            None => Err(FileFailure::AuthorityDenied),
        };
        if matches!(&admitted, Err(FileFailure::InvalidFileType)) {
            return self.deny(FileOperation::WriteNew, FileUpdateReason::Scope);
        }
        charge(&mut self.write, admitted.as_ref().map_or(0, |_| data.len()));
        let parent = admitted?;
        self.staged = Some(Staged {
            directory: index,
            path: rest.to_vec(),
            data: data.to_vec(),
            parent,
        });
        Ok(data.len())
    }

    fn create_dir(&mut self, _: &[u8]) -> Result<usize, FileFailure> {
        self.deny(FileOperation::OtherWrite, FileUpdateReason::Unsupported)
    }

    fn remove(&mut self, _: &[u8]) -> Result<usize, FileFailure> {
        self.deny(FileOperation::OtherWrite, FileUpdateReason::Unsupported)
    }

    fn write_atomic(&mut self, _: &[u8], _: &[u8]) -> Result<usize, FileFailure> {
        self.deny(FileOperation::OtherWrite, FileUpdateReason::Unsupported)
    }

    /// Fails instead of returning "not published", so the program cannot go on.
    fn write_atomic_checked(
        &mut self,
        _: &[u8],
        _: &[u8],
    ) -> Result<CheckedAtomicWriteOutcome, FileFailure> {
        self.deny(FileOperation::OtherWrite, FileUpdateReason::Unsupported)
    }
}

/// The separate read allowlist and the grants above as one provider. A denial
/// on either side stops both.
pub(crate) struct GrantedFiles<'a> {
    pub(crate) reads: Option<&'a mut FileReadAllowlist>,
    pub(crate) updates: &'a mut FileUpdates,
}

impl GrantedFiles<'_> {
    fn updates(&mut self) -> Result<&mut FileUpdates, FileFailure> {
        if self
            .reads
            .as_ref()
            .is_some_and(|reads| reads.denial().is_some())
        {
            return Err(FileFailure::AuthorityDenied);
        }
        Ok(&mut *self.updates)
    }
}

impl FileProvider for GrantedFiles<'_> {
    fn attempt(&mut self, operation: FileOperation) {
        self.updates.attempt(operation);
    }

    fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        match &mut self.reads {
            Some(_) if self.updates.denial().is_some() => Err(FileFailure::AuthorityDenied),
            Some(reads) => reads.read(path, max),
            None => self.updates.read(path, max),
        }
    }

    fn stat(&mut self, path: &[u8]) -> Result<FileMetadata, FileFailure> {
        self.updates()?.stat(path)
    }

    fn list(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        self.updates()?.list(path, max)
    }

    fn list_checked(&mut self, path: &[u8], max: usize) -> Result<Option<Vec<u8>>, FileFailure> {
        self.updates()?.list_checked(path, max)
    }

    fn write_new(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        self.updates()?.write_new(path, data)
    }

    fn create_dir(&mut self, path: &[u8]) -> Result<usize, FileFailure> {
        self.updates()?.create_dir(path)
    }

    fn remove(&mut self, path: &[u8]) -> Result<usize, FileFailure> {
        self.updates()?.remove(path)
    }

    fn write_atomic(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        self.updates()?.write_atomic(path, data)
    }

    fn write_atomic_checked(
        &mut self,
        path: &[u8],
        data: &[u8],
    ) -> Result<CheckedAtomicWriteOutcome, FileFailure> {
        self.updates()?.write_atomic_checked(path, data)
    }
}
