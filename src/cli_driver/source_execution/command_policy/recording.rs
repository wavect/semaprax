//! The `semaprax.command-recording.v1` file behind `--record` and `--replay`.
use super::{refuse, EFFECTS};
use semaprax::filesystem_provider::{validate_path, FileFailure, MAX_TEXT_FILE_BYTES};
use semaprax::interpreter::command_journal::{JournalCall, MAX_JOURNAL_BYTES, MAX_JOURNAL_CALLS};
use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const SCHEMA: &str = "semaprax.command-recording.v1";
/// Room for the journal bounds in hexadecimal, plus arguments and syntax.
const MAX_FILE: usize = 8 * 1024 * 1024;

/// Bytes as lowercase hexadecimal: paths and contents need not be UTF-8.
struct Hex(Vec<u8>);

impl Serialize for Hex {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut text = String::with_capacity(self.0.len() * 2);
        for byte in &self.0 {
            text.push(DIGITS[usize::from(byte >> 4)].into());
            text.push(DIGITS[usize::from(byte & 15)].into());
        }
        serializer.serialize_str(&text)
    }
}

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            _ => Err(D::Error::custom("expected lowercase hexadecimal")),
        };
        if text.len() % 2 != 0 {
            return Err(D::Error::custom("expected whole bytes"));
        }
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[high, low]| Ok(digit(high)? << 4 | digit(low)?))
            .collect::<Result<_, _>>()
            .map(Hex)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Call {
    ArgsLen {},
    ArgUtf8 {
        index: u64,
    },
    StdinRead {},
    ClockRead {
        ms: i64,
    },
    StdoutWrite {
        bytes: Hex,
    },
    StderrWrite {
        bytes: Hex,
    },
    FileRead {
        path: Hex,
        max: u64,
        result: Outcome,
    },
}

/// The bytes of a file, or the `semaprax.filesystem.v1` status of the read.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Outcome {
    Bytes(Hex),
    Status(u32),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Recording {
    schema: String,
    pub(super) source_digest: String,
    policy_digest: String,
    granted: Vec<String>,
    pub(super) max_steps: usize,
    pub(super) arguments: Vec<String>,
    stdin: Hex,
    calls: Vec<Call>,
    /// The `semaprax.command-run.v1` receipt of the run.
    pub(super) result: Value,
}

fn granted_names(granted: [bool; 6]) -> Vec<String> {
    EFFECTS
        .into_iter()
        .zip(granted)
        .filter(|(_, allowed)| *allowed)
        .map(|(effect, _)| effect.to_owned())
        .collect()
}

/// The statuses that a read of one admitted path can return.
const READ_FAILURES: [FileFailure; 5] = [
    FileFailure::NotFound,
    FileFailure::CapacityExceeded,
    FileFailure::IoFailure,
    FileFailure::AuthorityDenied,
    FileFailure::InvalidFileType,
];

impl Recording {
    #[allow(clippy::too_many_arguments, reason = "one argument per file field")]
    pub(super) fn new(
        source_digest: String,
        policy_digest: String,
        granted: [bool; 6],
        max_steps: usize,
        arguments: Vec<String>,
        stdin: Vec<u8>,
        calls: Vec<JournalCall>,
        result: Value,
    ) -> Self {
        let calls = calls
            .into_iter()
            .map(|call| match call {
                JournalCall::ArgsLen => Call::ArgsLen {},
                JournalCall::ArgUtf8 { index } => Call::ArgUtf8 { index },
                JournalCall::StdinRead => Call::StdinRead {},
                JournalCall::ClockRead { ms } => Call::ClockRead { ms },
                JournalCall::StdoutWrite(bytes) => Call::StdoutWrite { bytes: Hex(bytes) },
                JournalCall::StderrWrite(bytes) => Call::StderrWrite { bytes: Hex(bytes) },
                JournalCall::FileRead { path, max, result } => Call::FileRead {
                    path: Hex(path),
                    max,
                    result: match result {
                        Ok(bytes) => Outcome::Bytes(Hex(bytes)),
                        Err(failure) => Outcome::Status(failure.status_code()),
                    },
                },
            })
            .collect();
        Self {
            schema: SCHEMA.to_owned(),
            source_digest,
            policy_digest,
            granted: granted_names(granted),
            max_steps,
            arguments,
            stdin: Hex(stdin),
            calls,
            result,
        }
    }

    /// Read a recording as untrusted input. The caller checks its arguments and
    /// stdin against the same bounds as live input.
    pub(super) fn load(path: &Path, policy_digest: &str, granted: [bool; 6]) -> Result<Self, u8> {
        let recording = Self::read(path)?;
        if recording.policy_digest != policy_digest || recording.granted != granted_names(granted) {
            return Err(refuse("recording was made under another policy or grant"));
        }
        Ok(recording)
    }

    /// Read a recording without the policy it was made under.
    pub(super) fn read(path: &Path) -> Result<Self, u8> {
        if !path.is_file() {
            return Err(refuse("expected a regular recording file"));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| refuse("cannot read the recording"))?;
        if bytes.len() > MAX_FILE {
            return Err(refuse("recording exceeds its bound"));
        }
        let recording: Self =
            serde_json::from_slice(&bytes).map_err(|_| refuse("invalid recording"))?;
        if recording.schema != SCHEMA || !recording.result.is_object() {
            return Err(refuse("invalid recording"));
        }
        Ok(recording)
    }

    pub(super) fn take_stdin(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.stdin.0)
    }

    /// The time the recorded run saw. A run that never read it keeps none, and a
    /// changed program that does read it differs at that call.
    pub(super) fn clock_ms(&self) -> i64 {
        let read = self.calls.iter().find_map(|call| match call {
            Call::ClockRead { ms } => Some(*ms),
            _ => None,
        });
        read.unwrap_or(0)
    }

    pub(super) fn take_calls(&mut self) -> Result<Vec<JournalCall>, u8> {
        let mut size = 0usize;
        let calls = std::mem::take(&mut self.calls)
            .into_iter()
            .map(|call| {
                Some(match call {
                    Call::ArgsLen {} => JournalCall::ArgsLen,
                    Call::ArgUtf8 { index } => JournalCall::ArgUtf8 { index },
                    Call::StdinRead {} => JournalCall::StdinRead,
                    Call::ClockRead { ms } => JournalCall::ClockRead { ms },
                    Call::StdoutWrite { bytes: Hex(bytes) } => {
                        size += bytes.len();
                        JournalCall::StdoutWrite(bytes)
                    }
                    Call::StderrWrite { bytes: Hex(bytes) } => {
                        size += bytes.len();
                        JournalCall::StderrWrite(bytes)
                    }
                    Call::FileRead {
                        path: Hex(path),
                        max,
                        result,
                    } => {
                        validate_path(&path).ok()?;
                        size += path.len();
                        let result = match result {
                            Outcome::Bytes(Hex(bytes)) => {
                                (bytes.len() as u64 <= max && max <= MAX_TEXT_FILE_BYTES as u64)
                                    .then_some(())?;
                                size += bytes.len();
                                Ok(bytes)
                            }
                            Outcome::Status(code) => Err(READ_FAILURES
                                .into_iter()
                                .find(|failure| failure.status_code() == code)?),
                        };
                        JournalCall::FileRead { path, max, result }
                    }
                })
            })
            .collect::<Option<Vec<_>>>()
            .filter(|calls| calls.len() <= MAX_JOURNAL_CALLS && size <= MAX_JOURNAL_BYTES);
        calls.ok_or_else(|| refuse("invalid recording"))
    }
}

/// The new file of one `--record` run. It is created before the program can
/// have an effect and disappears again unless the run settles.
pub(super) struct Target {
    path: PathBuf,
    file: Option<std::fs::File>,
}

impl Target {
    #[cfg(unix)]
    pub(super) fn create(path: &Path) -> Result<Self, u8> {
        use std::os::unix::fs::OpenOptionsExt;
        // Create-new neither replaces a file nor follows a link at this name.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| refuse("cannot create the recording as a new file"))?;
        Ok(Self {
            path: path.to_owned(),
            file: Some(file),
        })
    }

    /// No standard way to create an owner-only file here.
    #[cfg(not(unix))]
    pub(super) fn create(_: &Path) -> Result<Self, u8> {
        Err(refuse("--record requires a Unix host"))
    }

    pub(super) fn write(mut self, recording: &Recording) -> Result<(), u8> {
        let mut text = serde_json::to_vec(recording).map_err(|_| refuse("cannot record"))?;
        text.push(b'\n');
        let mut file = self.file.as_ref().expect("an unwritten recording");
        if text.len() > MAX_FILE || file.write_all(&text).is_err() {
            return Err(refuse("cannot write the recording"));
        }
        self.file = None;
        Ok(())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        if self.file.take().is_some() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
