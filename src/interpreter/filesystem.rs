//! Invocation-scoped filesystem authority and checked owned-byte publication.
pub(crate) mod command;
pub(crate) mod provider_mode;
use super::command_journal::Attempt;
use super::effect_trace::{self, EffectOperand};
use super::{Environment, Evaluator, Flow, OwnedBytesValue, Value};
use crate::conformance::{NormalizedStatus, Retryability, StatusClass};
use crate::filesystem_ops as ops;
use crate::filesystem_provider::{FileFailure, FileOperation, FileProvider};
use crate::hir::{ResolvedHostCommandCall, ResolvedHostCommandOperation as Op};
use std::sync::Arc;

pub(super) struct FileState<'a> {
    provider: &'a mut dyn FileProvider,
    operations: u64,
    reserved: u64,
    /// The directories that the flags of a single-file run name, each as the
    /// text a path in it begins with (`source_grants`).
    pub(super) grants: Vec<Vec<u8>>,
    /// Whether a file that is read adds to the step budget (`CommandSteps`).
    pub(super) grows_steps: bool,
}
impl<'a> FileState<'a> {
    pub(super) fn new(provider: &'a mut dyn FileProvider) -> Self {
        Self {
            provider,
            operations: 0,
            reserved: 0,
            grants: Vec::new(),
            grows_steps: false,
        }
    }
    pub(super) fn settle(self) {
        self.provider.settle();
    }
    fn reserve(&mut self, count: u64) -> Result<(), Flow> {
        self.operations = self
            .operations
            .checked_add(1)
            .ok_or_else(|| failure(FileFailure::CapacityExceeded))?;
        self.reserved = self
            .reserved
            .checked_add(count)
            .ok_or_else(|| failure(FileFailure::CapacityExceeded))?;
        if self.operations > self.provider.operation_limit().0
            || self.reserved > ops::MAX_TOTAL_BYTES
        {
            return Err(failure(FileFailure::CapacityExceeded));
        }
        Ok(())
    }
    /// The path grammar, or a path in a directory that a flag names; the
    /// provider of such a run checks what follows the directory.
    fn admit(&self, path: &[u8]) -> Result<(), FileFailure> {
        if self
            .grants
            .iter()
            .any(|directory| crate::source_grants::below(directory, path).is_some())
        {
            return Ok(());
        }
        crate::filesystem_provider::validate_path(path)
    }
    /// Count a `file_status` call, which never fails. True while the read it
    /// stands before is still within the operations of the run.
    fn counts_status(&mut self) -> bool {
        self.operations = self.operations.saturating_add(1);
        self.operations < self.provider.operation_limit().0
    }
}
fn failure(error: FileFailure) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            ops::STATUS_DOMAIN,
            error.status_code(),
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("closed filesystem status"),
    )
}
fn prefix(bytes: &[u8], length: u64) -> Result<&[u8], Flow> {
    let count = usize::try_from(length).map_err(|_| failure(FileFailure::CapacityExceeded))?;
    bytes
        .get(..count)
        .ok_or_else(|| failure(FileFailure::CapacityExceeded))
}
/// Note the call with its path, then the limit of a read or the bytes of a
/// write. A length beyond its slice, which the operation refuses, notes none.
fn note_call(operation: Op, values: &[Value]) {
    effect_trace::note(ops::name(operation), || {
        let bytes = |bytes: &[u8], length: u64| {
            EffectOperand::Bytes(prefix(bytes, length).unwrap_or_default().to_vec())
        };
        let [Value::BorrowedSlice(path), Value::Usize(length), rest @ ..] = values else {
            return Vec::new();
        };
        let mut operands = vec![bytes(path.bytes(), *length)];
        match rest {
            [Value::Usize(max)] => operands.push(EffectOperand::Number(*max)),
            [Value::BorrowedSlice(data), Value::Usize(length)] => {
                operands.push(bytes(data.bytes(), *length));
            }
            _ => {}
        }
        operands
    });
}
impl Evaluator<'_> {
    pub(super) fn evaluate_filesystem_operation(
        &mut self,
        call: &ResolvedHostCommandCall,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        if call.args.len() != ops::arity(call.operation) {
            return Err(Flow::Guard("invalid filesystem arity"));
        }
        let mut values = Vec::with_capacity(call.args.len());
        for argument in &call.args {
            values.push(self.evaluate(argument, environment, depth)?);
        }
        let read = (call.operation == Op::FileRead).then(effect_trace::pending_read);
        note_call(call.operation, &values);
        match call.operation {
            Op::FileRead => self.note_attempt(Attempt::FileRead),
            Op::FileStat => self.note_attempt(Attempt::FileStat),
            Op::FileList | Op::FileListChecked => self.note_attempt(Attempt::FileList),
            _ => {}
        }
        let state = self
            .command_input
            .as_mut()
            .and_then(|input| input.filesystem.as_mut())
            .ok_or_else(|| failure(FileFailure::AuthorityDenied))?;
        state.provider.attempt(match call.operation {
            Op::FileRead => FileOperation::Read,
            Op::FileStat => FileOperation::Stat,
            Op::FileList | Op::FileListChecked => FileOperation::List,
            Op::FileWriteNew => FileOperation::WriteNew,
            _ => FileOperation::OtherWrite,
        });
        match (call.operation, values.as_slice()) {
            (
                Op::FileRead | Op::FileList | Op::FileListChecked,
                [Value::BorrowedSlice(path), Value::Usize(length), Value::Usize(max)],
            ) => {
                // The unavailable marker takes one byte even on a zero-limit call.
                let checked = call.operation == Op::FileListChecked;
                let charge = if checked { (*max).max(1) } else { *max };
                state.reserve(charge)?;
                let path =
                    prefix(path.bytes(), *length).map_err(|_| failure(FileFailure::InvalidPath))?;
                if !(path.is_empty() && ops::permits_root(call.operation)) {
                    crate::filesystem_provider::validate_path(path).map_err(failure)?;
                }
                if *max > ops::MAX_FILE_BYTES {
                    return Err(failure(FileFailure::CapacityExceeded));
                }
                let next = self
                    .next_byte_allocation
                    .checked_add(1)
                    .ok_or_else(|| failure(FileFailure::CapacityExceeded))?;
                if next > crate::byte_data_capacity::MAX_BYTES_COPY_SITES {
                    return Err(failure(FileFailure::CapacityExceeded));
                }
                let reserved_payload = self
                    .allocated_byte_payload
                    .checked_add(charge)
                    .ok_or_else(|| failure(FileFailure::CapacityExceeded))?;
                if reserved_payload > crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES {
                    return Err(failure(FileFailure::CapacityExceeded));
                }
                let response = if checked {
                    state.provider.list_checked(path, *max as usize)
                } else if call.operation == Op::FileList {
                    state.provider.list(path, *max as usize).map(Some)
                } else {
                    state.provider.read(path, *max as usize).map(Some)
                }
                .map_err(failure)?;
                let bytes = if let Some(bytes) = response {
                    if call.operation == Op::FileList {
                        ops::validate_listing(&bytes).map_err(failure)?;
                    }
                    if bytes.len() as u64 > *max {
                        return Err(failure(FileFailure::CapacityExceeded));
                    }
                    if checked {
                        ops::validate_listing(&bytes).map_err(failure)?;
                    }
                    bytes
                } else {
                    // A canonical nonempty directory listing is at least two bytes.
                    vec![0]
                };
                self.next_byte_allocation = next;
                self.allocated_byte_payload += bytes.len() as u64;
                if state.grows_steps {
                    self.budget =
                        super::source_command::steps_after_input(self.budget, bytes.len());
                }
                let empty = bytes.is_empty();
                let result = Value::Bytes(OwnedBytesValue {
                    allocation: next,
                    bytes: Arc::<[u8]>::from(bytes).into(),
                });
                if let Some(read) = read {
                    read.answered(empty);
                }
                Ok(result)
            }
            (
                Op::FileWriteAtomicChecked,
                [Value::BorrowedSlice(path), Value::Usize(length), Value::BorrowedSlice(data), Value::Usize(data_length)],
            ) => {
                // Reservation remains nonrefundable even where the checked
                // operation can prove it did not publish. Budget denial is a
                // host setup failure, not one of HOSTOUT-001's values.
                state.reserve(*data_length)?;
                let path = match prefix(path.bytes(), *length) {
                    Ok(path) if crate::filesystem_provider::validate_path(path).is_ok() => path,
                    _ => return Ok(Value::Usize(1)),
                };
                if *data_length > ops::MAX_FILE_BYTES {
                    return Ok(Value::Usize(1));
                }
                let data = match prefix(data.bytes(), *data_length) {
                    Ok(data) => data,
                    Err(_) => return Ok(Value::Usize(1)),
                };
                let outcome = state
                    .provider
                    .write_atomic_checked(path, data)
                    .map_err(failure)?;
                Ok(Value::Usize(outcome.code()))
            }
            (
                Op::FileWriteNew | Op::FileWriteAtomic,
                [Value::BorrowedSlice(path), Value::Usize(length), Value::BorrowedSlice(data), Value::Usize(data_length)],
            ) => {
                state.reserve(*data_length)?;
                let path =
                    prefix(path.bytes(), *length).map_err(|_| failure(FileFailure::InvalidPath))?;
                state.admit(path).map_err(failure)?;
                if *data_length > ops::MAX_FILE_BYTES {
                    return Err(failure(FileFailure::CapacityExceeded));
                }
                let data = prefix(data.bytes(), *data_length)?;
                let written = if call.operation == Op::FileWriteAtomic {
                    state.provider.write_atomic(path, data)
                } else {
                    state.provider.write_new(path, data)
                }
                .map_err(failure)?;
                if written != data.len() {
                    return Err(failure(FileFailure::IoFailure));
                }
                Ok(Value::Usize(written as u64))
            }
            (
                Op::FileStat | Op::FileCreateDir | Op::FileRemove,
                [Value::BorrowedSlice(path), Value::Usize(length)],
            ) => {
                state.reserve(0)?;
                let path =
                    prefix(path.bytes(), *length).map_err(|_| failure(FileFailure::InvalidPath))?;
                if !(path.is_empty() && ops::permits_root(call.operation)) {
                    crate::filesystem_provider::validate_path(path).map_err(failure)?;
                }
                let result = match call.operation {
                    Op::FileStat => {
                        ops::encode_metadata(state.provider.stat(path).map_err(failure)?)
                            .map_err(failure)?
                    }
                    Op::FileCreateDir => {
                        state.provider.create_dir(path).map_err(failure)?;
                        0
                    }
                    Op::FileRemove => {
                        state.provider.remove(path).map_err(failure)?;
                        0
                    }
                    _ => unreachable!(),
                };
                Ok(Value::Usize(result))
            }
            _ => Err(Flow::Guard("ill-typed filesystem operation")),
        }
    }

    /// Text Toolkit v1 `file_read_text`: the same operation count, path grammar,
    /// and provider as `file_read`, with the whole path view as its logical
    /// extent. It has its own per-file bound, which with the operation count
    /// bounds what a run reads, so it reserves no bytes. Absent authority is `AUTHORITY_DENIED`.
    pub(super) fn read_file_text(&mut self, path: &[u8]) -> Result<Vec<u8>, Flow> {
        let max = crate::string_ops::MAX_FILE_TEXT_BYTES;
        self.note_attempt(Attempt::FileReadText);
        effect_trace::note(crate::string_ops::FILE_READ_TEXT_NAME, || {
            vec![EffectOperand::Bytes(path.to_vec())]
        });
        let state = self
            .command_input
            .as_mut()
            .and_then(|input| input.filesystem.as_mut())
            .ok_or_else(|| failure(FileFailure::AuthorityDenied))?;
        state.provider.attempt(FileOperation::Read);
        state.reserve(0)?;
        state.admit(path).map_err(failure)?;
        let bytes = state.provider.read(path, max as usize).map_err(failure)?;
        if bytes.len() as u64 > max {
            return Err(failure(FileFailure::CapacityExceeded));
        }
        if state.grows_steps {
            self.budget = super::source_command::steps_after_input(self.budget, bytes.len());
        }
        Ok(bytes)
    }

    /// `file_status`: what `file_read_text` of `path` would meet, as a value.
    /// Zero for a regular file that opens for reading within the bound of one
    /// file, otherwise the `semaprax.filesystem.v1` code. It is one file
    /// operation, noted as the read it stands for, and answers 4 when the read
    /// after it would be one operation too many. The provider's `stat` does not
    /// open the file, so it cannot tell that a read is refused; the read can.
    pub(super) fn file_status(&mut self, path: &[u8]) -> i64 {
        let max = crate::string_ops::MAX_FILE_TEXT_BYTES;
        self.note_attempt(Attempt::FileStatus);
        effect_trace::note(crate::string_ops::FILE_READ_TEXT_NAME, || {
            vec![EffectOperand::Bytes(path.to_vec())]
        });
        let Some(state) = self
            .command_input
            .as_mut()
            .and_then(|input| input.filesystem.as_mut())
        else {
            return i64::from(FileFailure::AuthorityDenied.status_code());
        };
        if !state.counts_status() {
            return i64::from(FileFailure::CapacityExceeded.status_code());
        }
        let found = state
            .admit(path)
            .and_then(|()| state.provider.read(path, max as usize));
        match found {
            Ok(bytes) if bytes.len() as u64 > max => {
                i64::from(FileFailure::CapacityExceeded.status_code())
            }
            Ok(_) => 0,
            Err(error) => i64::from(error.status_code()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::filesystem_provider::{FileFailure, FileKind, FileMetadata, FileProvider};
    struct Provider {
        calls: usize,
        settlements: usize,
        malformed: bool,
    }
    impl FileProvider for Provider {
        fn read(&mut self, _: &[u8], _: usize) -> Result<Vec<u8>, FileFailure> {
            Err(FileFailure::AuthorityDenied)
        }
        fn write_new(&mut self, _: &[u8], _: &[u8]) -> Result<usize, FileFailure> {
            Err(FileFailure::AuthorityDenied)
        }
        fn stat(&mut self, path: &[u8]) -> Result<FileMetadata, FileFailure> {
            assert!(path.is_empty());
            self.calls += 1;
            Ok(FileMetadata {
                kind: FileKind::Directory,
                size: 0,
            })
        }
        fn list(&mut self, path: &[u8], _: usize) -> Result<Vec<u8>, FileFailure> {
            assert!(path.is_empty());
            self.calls += 1;
            Ok(if self.malformed {
                b"b\0a\0".to_vec()
            } else {
                b"a\0b\0".to_vec()
            })
        }
        fn settle(&mut self) {
            self.settlements += 1;
        }
    }
    #[test]
    fn filesystem_v2_root_metadata_and_invalid_listing_settle() {
        let text = r#"
module fs.v2;
permit { fs.read }
@id("fs.main") fn main()->i64 { 0 }
@id("fs.run") fn run()->bool uses { fs.read } {
    let path=[0u8];
    let metadata=file_stat(array_as_slice(path),0usize);
    let names=file_list(array_as_slice(path),0usize,8usize);
    metadata==2usize && byte_len(bytes_as_slice(names))==4usize
}
"#;
        let source = crate::check(text, "fs-v2.spx").unwrap();
        let program = crate::hir::resolve(&source).unwrap();
        let mut provider = Provider {
            calls: 0,
            settlements: 0,
            malformed: false,
        };
        assert!(crate::hosted_interpreter::execute_filesystem_command(
            &program,
            "fs.run",
            &mut provider,
            1000
        )
        .is_err());
        assert_eq!(provider.calls, 0);
        let run = crate::hosted_interpreter::execute_filesystem_command_v2(
            &program,
            "fs.run",
            &mut provider,
            1000,
        )
        .unwrap();
        assert!(matches!(
            run.outcome,
            crate::interpreter::CommandEvaluationOutcome::ReturnedBool(true)
        ));
        provider.malformed = true;
        let run = crate::hosted_interpreter::execute_filesystem_command_v2(
            &program,
            "fs.run",
            &mut provider,
            1000,
        )
        .unwrap();
        match run.outcome {
            crate::interpreter::CommandEvaluationOutcome::LanguageFailure(status) => {
                assert_eq!(status.code(), 5)
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(provider.calls, 4);
        assert_eq!(provider.settlements, 2);
    }

    #[test]
    fn checked_atomic_write_returns_domain_outcome_and_v2_rejects_its_reachable_call() {
        let text = r#"
module fs.v3;
permit { fs.write }
@id("fs.main") fn main()->i64 { 0 }
@id("fs.run") fn run()->bool uses { fs.write } {
    let path=[116u8,97u8,114u8,103u8,101u8,116u8];
    let data=[110u8,101u8,119u8];
    file_write_atomic_checked(array_as_slice(path),6usize,array_as_slice(data),3usize)==2usize
}
"#;
        let source = crate::check(text, "fs-v3.spx").unwrap();
        let program = crate::hir::resolve(&source).unwrap();
        let mut provider = crate::filesystem_provider::FixtureFileProvider::new(
            [(b"target".to_vec(), b"old".to_vec())],
            true,
        )
        .unwrap();
        provider.set_checked_atomic_fault(Some(
            crate::filesystem_provider::CheckedAtomicWriteFault::CommitOutcomeUnknown,
        ));
        assert!(crate::hosted_interpreter::execute_filesystem_command_v2(
            &program,
            "fs.run",
            &mut provider,
            1000
        )
        .is_err());
        let run = crate::hosted_interpreter::execute_filesystem_command_v3(
            &program,
            "fs.run",
            &mut provider,
            1000,
        )
        .unwrap();
        assert!(matches!(
            run.outcome,
            crate::interpreter::CommandEvaluationOutcome::ReturnedBool(true)
        ));
        assert_eq!(provider.read(b"target", 3), Ok(b"new".to_vec()));
    }
}
