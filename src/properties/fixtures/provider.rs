//! Ordered host answers for one property attempt.
//!
//! The script is the only source of file contents: nothing here opens a host
//! file. An attempt may consume any prefix of the script. The first operation
//! that departs from it is sticky, so source that observes a failure as a value
//! cannot turn that attempt into a pass.

use crate::digest_hex::sha256_hex;
use crate::filesystem_provider::{
    validate_path, CheckedAtomicWriteOutcome, FileFailure, FileMetadata, FileOperation,
    FileProvider,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Below the evaluator's own operation limit, so a script always ends first.
const MAX_SCRIPT_OPERATIONS: usize = 32;
const MAX_SCRIPT_PATH_BYTES: usize = 256;
const MAX_ANSWER_BYTES: usize = 16_384;
const MAX_SCRIPT_BYTES: usize = 32_768;

const UNEXPECTED: &str = "unexpected_operation";
const EXHAUSTED: &str = "script_exhausted";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Access {
    Read,
    /// `file_write_new`: the path must not exist yet.
    Write,
}

#[derive(Debug)]
struct Step {
    access: Access,
    path: String,
    bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(super) struct Script {
    steps: Arc<[Step]>,
}

impl Script {
    /// Admit a finite script whose answers describe one consistent filesystem.
    /// A `Value` has already lost duplicate object keys, so the caller must
    /// refuse those in the request text before it builds one.
    pub(super) fn parse(value: &Value) -> Result<Self, String> {
        let items = value.as_array().ok_or("script must be an array")?;
        if items.len() > MAX_SCRIPT_OPERATIONS {
            return Err(format!("script exceeds {MAX_SCRIPT_OPERATIONS} operations"));
        }
        let mut steps = Vec::with_capacity(items.len());
        let mut total = 0;
        for (index, item) in items.iter().enumerate() {
            let step = parse_step(item).map_err(|error| format!("script[{index}]: {error}"))?;
            total += step.bytes.len();
            if total > MAX_SCRIPT_BYTES {
                return Err(format!("script exceeds {MAX_SCRIPT_BYTES} payload bytes"));
            }
            steps.push(step);
        }
        check_consistency(&steps)?;
        Ok(Self {
            steps: steps.into(),
        })
    }
}

fn parse_step(item: &Value) -> Result<Step, String> {
    let object = item.as_object().ok_or("operation must be an object")?;
    if let Some(key) = object
        .keys()
        .find(|key| !matches!(key.as_str(), "op" | "path" | "bytes"))
    {
        return Err(format!("unknown field {key:?}"));
    }
    let access = match object.get("op").and_then(Value::as_str) {
        Some("read") => Access::Read,
        Some("write") => Access::Write,
        _ => return Err("op must be \"read\" or \"write\"".to_owned()),
    };
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .ok_or("path must be a string")?;
    if path.len() > MAX_SCRIPT_PATH_BYTES
        || path.chars().any(char::is_control)
        || validate_path(path.as_bytes()).is_err()
    {
        return Err(format!(
            "path must be a relative file path of at most {MAX_SCRIPT_PATH_BYTES} bytes"
        ));
    }
    let values = object
        .get("bytes")
        .and_then(Value::as_array)
        .ok_or("bytes must be an array")?;
    if values.len() > MAX_ANSWER_BYTES {
        return Err(format!("bytes exceeds {MAX_ANSWER_BYTES} values"));
    }
    let bytes = values
        .iter()
        .map(|value| value.as_u64().and_then(|byte| u8::try_from(byte).ok()))
        .collect::<Option<Vec<u8>>>()
        .ok_or("bytes must contain integers from 0 to 255")?;
    Ok(Step {
        access,
        path: path.to_owned(),
        bytes,
    })
}

/// Attempts match steps exactly and in order, so a script that is consistent
/// here stays consistent for every prefix an attempt consumes.
fn check_consistency(steps: &[Step]) -> Result<(), String> {
    let mut files: BTreeMap<&str, &[u8]> = BTreeMap::new();
    for (index, step) in steps.iter().enumerate() {
        match (step.access, files.get(step.path.as_str())) {
            (Access::Write, Some(_)) => {
                return Err(format!(
                    "script[{index}]: write names a file that already exists"
                ));
            }
            (Access::Read, Some(known)) if *known != step.bytes.as_slice() => {
                return Err(format!(
                    "script[{index}]: read disagrees with the earlier contents of this file"
                ));
            }
            (Access::Read, Some(_)) => {}
            (_, None) => {
                if files
                    .keys()
                    .any(|known| is_below(known, &step.path) || is_below(&step.path, known))
                {
                    return Err(format!("script[{index}]: path uses a file as a directory"));
                }
                files.insert(&step.path, &step.bytes);
            }
        }
    }
    Ok(())
}

fn is_below(parent: &str, path: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Fresh state for one attempt. Construct another for each shrink or replay.
pub(super) struct ScriptedFiles {
    script: Script,
    consumed: usize,
    /// Named by the evaluator but not yet dispatched. If it stays here, the
    /// evaluator refused the operands before asking this provider.
    pending: Option<FileOperation>,
    failure: Option<&'static str>,
    /// At most one entry per step, plus the operation that departed from them.
    observed: Vec<Value>,
}

impl ScriptedFiles {
    pub(super) fn new(script: &Script) -> Self {
        Self {
            script: script.clone(),
            consumed: 0,
            pending: None,
            failure: None,
            observed: Vec::new(),
        }
    }

    /// Why this attempt left its script, even if the source recovered.
    pub(super) fn failure(&self) -> Option<&'static str> {
        self.failure
            .or_else(|| self.pending.map(|_| self.departure()))
    }

    pub(super) fn observed(&self) -> Value {
        let mut operations = self.observed.clone();
        operations.extend(self.pending.map(|operation| self.refused(operation)));
        json!({
            "scripted": self.script.steps.len(),
            "consumed": self.consumed,
            "operations": operations,
        })
    }

    fn departure(&self) -> &'static str {
        if self.consumed < self.script.steps.len() {
            UNEXPECTED
        } else {
            EXHAUSTED
        }
    }

    fn refused(&self, operation: FileOperation) -> Value {
        json!({
            "op": match operation {
                FileOperation::Read => "read",
                FileOperation::Stat => "stat",
                FileOperation::List => "list",
                FileOperation::WriteNew => "write",
                FileOperation::OtherWrite => "other_write",
            },
            "result": self.departure(),
            "refused_before_dispatch": true,
        })
    }

    /// Record an announced operation that never reached this provider.
    fn close_pending(&mut self) {
        if let Some(operation) = self.pending.take() {
            let entry = self.refused(operation);
            self.observed.push(entry);
            self.failure = Some(self.departure());
        }
    }

    /// Settle the announcement of the operation now being dispatched. A
    /// `file_status` read is not announced, so none may be waiting.
    fn dispatch(&mut self, operation: FileOperation) -> Result<(), FileFailure> {
        if self.pending == Some(operation) {
            self.pending = None;
        } else {
            self.close_pending();
        }
        match self.failure {
            Some(_) => Err(FileFailure::AuthorityDenied),
            None => Ok(()),
        }
    }

    fn depart(&mut self, name: &str, path: &[u8], data: Option<&[u8]>) -> FileFailure {
        let reason = self.departure();
        self.observed.push(entry(name, path, data, reason));
        self.failure = Some(reason);
        FileFailure::AuthorityDenied
    }

    fn unsupported(
        &mut self,
        operation: FileOperation,
        name: &str,
        path: &[u8],
        data: Option<&[u8]>,
    ) -> FileFailure {
        match self.dispatch(operation) {
            Ok(()) => self.depart(name, path, data),
            Err(error) => error,
        }
    }
}

fn entry(name: &str, path: &[u8], data: Option<&[u8]>, result: &str) -> Value {
    let mut entry = json!({ "op": name, "result": result });
    match std::str::from_utf8(path) {
        Ok(path) => entry["path"] = json!(path),
        Err(_) => entry["path_bytes"] = json!(path),
    }
    match data {
        Some(data) if data.len() <= MAX_ANSWER_BYTES => entry["bytes"] = json!(data),
        Some(data) => {
            entry["byte_count"] = json!(data.len());
            entry["bytes_sha256"] = json!(sha256_hex(data));
        }
        None => {}
    }
    entry
}

impl FileProvider for ScriptedFiles {
    fn attempt(&mut self, operation: FileOperation) {
        self.close_pending();
        if self.failure.is_none() {
            self.pending = Some(operation);
        }
    }

    fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        self.dispatch(FileOperation::Read)?;
        let answer = self
            .script
            .steps
            .get(self.consumed)
            .filter(|step| step.access == Access::Read && step.path.as_bytes() == path)
            .map(|step| step.bytes.clone());
        let Some(bytes) = answer else {
            return Err(self.depart("read", path, None));
        };
        self.consumed += 1;
        // The operation is the scripted one; its source limit is too small.
        let fits = bytes.len() <= max;
        let result = if fits {
            "answered"
        } else {
            "capacity_exceeded"
        };
        self.observed
            .push(entry("read", path, Some(&bytes), result));
        if fits {
            Ok(bytes)
        } else {
            Err(FileFailure::CapacityExceeded)
        }
    }

    fn write_new(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        self.dispatch(FileOperation::WriteNew)?;
        let matches = self.script.steps.get(self.consumed).is_some_and(|step| {
            step.access == Access::Write && step.path.as_bytes() == path && step.bytes == data
        });
        if !matches {
            return Err(self.depart("write", path, Some(data)));
        }
        self.consumed += 1;
        self.observed
            .push(entry("write", path, Some(data), "answered"));
        Ok(data.len())
    }

    fn stat(&mut self, path: &[u8]) -> Result<FileMetadata, FileFailure> {
        Err(self.unsupported(FileOperation::Stat, "stat", path, None))
    }

    fn list(&mut self, path: &[u8], _max: usize) -> Result<Vec<u8>, FileFailure> {
        Err(self.unsupported(FileOperation::List, "list", path, None))
    }

    fn list_checked(&mut self, path: &[u8], _max: usize) -> Result<Option<Vec<u8>>, FileFailure> {
        Err(self.unsupported(FileOperation::List, "list_checked", path, None))
    }

    fn create_dir(&mut self, path: &[u8]) -> Result<usize, FileFailure> {
        Err(self.unsupported(FileOperation::OtherWrite, "create_dir", path, None))
    }

    fn remove(&mut self, path: &[u8]) -> Result<usize, FileFailure> {
        Err(self.unsupported(FileOperation::OtherWrite, "remove", path, None))
    }

    fn write_atomic(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        Err(self.unsupported(FileOperation::OtherWrite, "write_atomic", path, Some(data)))
    }

    fn write_atomic_checked(
        &mut self,
        path: &[u8],
        data: &[u8],
    ) -> Result<CheckedAtomicWriteOutcome, FileFailure> {
        Err(self.unsupported(
            FileOperation::OtherWrite,
            "write_atomic_checked",
            path,
            Some(data),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip() -> Script {
        Script::parse(&json!([
            { "op": "write", "path": "out", "bytes": [65] },
            { "op": "read", "path": "out", "bytes": [65] },
        ]))
        .unwrap()
    }

    #[test]
    fn prefixes_pass_and_each_attempt_starts_fresh() {
        let script = round_trip();
        assert_eq!(ScriptedFiles::new(&script).failure(), None);
        for _ in 0..2 {
            let mut files = ScriptedFiles::new(&script);
            files.attempt(FileOperation::WriteNew);
            assert_eq!(files.write_new(b"out", b"A"), Ok(1));
            assert_eq!(files.failure(), None);
            files.attempt(FileOperation::Read);
            assert_eq!(files.read(b"out", 1), Ok(b"A".to_vec()));
            assert_eq!(files.failure(), None);
            assert_eq!(files.observed()["consumed"], 2);
        }
    }

    #[test]
    fn unexpected_and_exhausted_are_distinct_and_sticky() {
        let script = round_trip();
        let mut files = ScriptedFiles::new(&script);
        assert!(files.write_new(b"out", b"B").is_err());
        assert_eq!(files.failure(), Some(UNEXPECTED));
        assert!(files.write_new(b"out", b"A").is_err());
        assert_eq!(files.observed()["consumed"], 0);
        assert_eq!(files.observed()["operations"][0]["bytes"], json!([66]));

        let mut files = ScriptedFiles::new(&script);
        files.write_new(b"out", b"A").unwrap();
        files.read(b"out", 1).unwrap();
        assert!(files.read(b"out", 1).is_err());
        assert_eq!(files.failure(), Some(EXHAUSTED));
    }

    #[test]
    fn unsupported_and_undispatched_operations_are_failures() {
        let script = round_trip();
        let mut files = ScriptedFiles::new(&script);
        files.attempt(FileOperation::OtherWrite);
        assert!(files.write_atomic_checked(b"out", b"A").is_err());
        assert_eq!(files.failure(), Some(UNEXPECTED));

        let mut files = ScriptedFiles::new(&script);
        files.attempt(FileOperation::OtherWrite);
        assert_eq!(files.failure(), Some(UNEXPECTED));
        assert_eq!(
            files.observed()["operations"][0]["refused_before_dispatch"],
            true
        );
        assert!(files.read(b"out", 1).is_err());
        assert_eq!(files.failure(), Some(UNEXPECTED));
    }

    #[test]
    fn a_small_read_limit_consumes_its_answer() {
        let script = Script::parse(&json!([{ "op": "read", "path": "in", "bytes": [1, 2] }]));
        let mut files = ScriptedFiles::new(&script.unwrap());
        assert_eq!(files.read(b"in", 1), Err(FileFailure::CapacityExceeded));
        assert_eq!(files.failure(), None);
        assert_eq!(
            files.observed()["operations"][0]["result"],
            "capacity_exceeded"
        );
    }

    #[test]
    fn malformed_and_contradictory_scripts_are_refused() {
        let step =
            |op: &str, path: &str, byte: i64| json!({"op": op, "path": path, "bytes": [byte]});
        for script in [
            json!({}),
            json!([{ "op": "read", "path": "a" }]),
            json!([{ "op": "read", "path": "a", "bytes": [], "extra": 1 }]),
            json!([step("remove", "a", 1)]),
            json!([step("read", "../a", 1)]),
            json!([step("read", "/a", 1)]),
            json!([step("read", "a\n", 1)]),
            json!([step("read", "a", 256)]),
            json!([step("read", "a", -1)]),
            json!([step("write", "a", 1), step("read", "a", 2)]),
            json!([step("read", "a", 1), step("write", "a", 1)]),
            json!([step("write", "a", 1), step("write", "a/b", 1)]),
            Value::Array(vec![step("read", "a", 1); MAX_SCRIPT_OPERATIONS + 1]),
            json!([{ "op": "read", "path": "a", "bytes": vec![0; MAX_ANSWER_BYTES + 1] }]),
        ] {
            assert!(Script::parse(&script).is_err(), "{script}");
        }
        assert!(Script::parse(&json!([])).is_ok());
    }
}
