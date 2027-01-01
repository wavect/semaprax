//! Scoped file reads of a compiled command under policy.
//!
//! The command is compiled for Filesystem I/O v1, whose only file access is a
//! host callback. Both hosts forward that callback over their private pipes.
//! This process answers from the `FileReadAllowlist` that the interpreter uses,
//! so the held directories, the counts and the first denial stay here. The
//! child receives neither a directory nor a limit.
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use semaprax::filesystem_provider::{
    FileFailure, FileProvider, FileReadAllowlist, MAX_FILE_BYTES, MAX_OPERATIONS, MAX_PATH_BYTES,
};
use semaprax::{codegen, hir, wasm};

use super::{
    cli, compile_native, denied, describe, file_failure, policy_wasm, refuse, report, Artifact,
    Files, Plan, FILE_READ,
};

const NATIVE_HOST: &str = include_str!("policy_files.c");
const WASM_HOST: &str = include_str!("policy_files.cjs");

/// The tags that begin each message of a child.
const READ: u8 = 1;
const RETURNED: u8 = 2;
const FAILED: u8 = 3;

enum Settled {
    Returned(bool),
    /// The `semaprax.filesystem.v1` code, or zero for any other failure.
    Failed(u32),
}

/// What the profile cannot carry is refused before the source is read.
pub(super) fn admit(plan: &Plan, arguments: &[String]) -> Result<(), u8> {
    if !arguments.is_empty() {
        return Err(refuse("compiled file reads take no program arguments"));
    }
    let limits = &plan.budget.invocation;
    let required = [
        limits.arguments_read,
        limits.stdin_read,
        limits.stdout_write,
        limits.stderr_write,
    ]
    .iter()
    .any(|limit| limit.minimum != 0);
    if required || !plan.budget.functions.is_empty() {
        return Err(refuse(
            "compiled file reads support neither call limits nor minimum counts",
        ));
    }
    Ok(())
}

pub(super) fn emit(
    program: &hir::ResolvedProgram,
    entry: &str,
    native: bool,
) -> Result<Artifact, u8> {
    if program.permits != [FILE_READ] {
        return Err(refuse(
            "compiled file reads require a module that permits fs.read and nothing else",
        ));
    }
    let emitted = if native {
        codegen::emit_hir_c_with_filesystem_io(program, entry).map(Artifact::Native)
    } else {
        wasm::emit_resolved_filesystem_ops_v1(program, entry).map(Artifact::Wasm)
    };
    emitted.map_err(|error| report(&[error], false))
}

pub(super) fn run(
    artifact: &Artifact,
    entry: &str,
    files: &mut FileReadAllowlist,
    limits: &Files,
) -> Result<(), u8> {
    cli::help::mark_program_exit_status();
    let settled = match artifact {
        Artifact::Native(source) => {
            let scratch = compile_native(&format!("{source}\n{NATIVE_HOST}"))?;
            let settled = native(scratch.path(), files);
            let _ = scratch.cleanup();
            settled
        }
        Artifact::Wasm(module) => node(module, entry, files),
    };
    // The guest refuses a malformed path itself, as the evaluator does.
    if let Ok(Settled::Failed(code)) = &settled {
        if *code == FileFailure::InvalidPath.status_code() {
            files.deny_path();
        }
    }
    // A denial stands whatever the child reports after it.
    if let Some(failure) = file_failure(files, limits) {
        return denied(describe(&failure).as_deref());
    }
    match settled {
        Ok(Settled::Returned(true)) => Ok(()),
        Ok(Settled::Returned(false)) => Err(1),
        Ok(Settled::Failed(code)) if code != 0 => denied(Some(&format!(
            "language status semaprax.status.v1/semaprax.filesystem.v1/{code}"
        ))),
        Ok(Settled::Failed(_)) | Err(_) => denied(None),
    }
}

fn native(path: &Path, files: &mut FileReadAllowlist) -> io::Result<Settled> {
    let mut command = super::super::super::native_child::command(path, &[]);
    serve(&mut command, &[], files)
}

fn node(module: &[u8], entry: &str, files: &mut FileReadAllowlist) -> io::Result<Settled> {
    let length = |bytes: &[u8]| {
        u32::try_from(bytes.len())
            .map(u32::to_le_bytes)
            .map_err(|_| invalid())
    };
    let (name, code) = (length(entry.as_bytes())?, length(module)?);
    serve(
        &mut policy_wasm::node(WASM_HOST),
        &[&name, &code, entry.as_bytes(), module],
        files,
    )
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn serve(
    command: &mut Command,
    preface: &[&[u8]],
    files: &mut FileReadAllowlist,
) -> io::Result<Settled> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let settled = converse(&mut child, preface, files);
    if settled.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let settled = settled?;
    if status.success() {
        Ok(settled)
    } else {
        Err(invalid())
    }
}

/// Answer reads until the child settles. Each side waits for the other, so
/// neither pipe can fill while its reader writes.
fn converse(
    child: &mut Child,
    preface: &[&[u8]],
    files: &mut FileReadAllowlist,
) -> io::Result<Settled> {
    let mut to = child.stdin.take().ok_or_else(invalid)?;
    let mut from = child.stdout.take().ok_or_else(invalid)?;
    for part in preface {
        to.write_all(part)?;
    }
    for _ in 0..=MAX_OPERATIONS {
        let mut tag = [0];
        from.read_exact(&mut tag)?;
        let value = word(&mut from)?;
        let settled = match (tag[0], value) {
            (READ, _) => {
                let length = value as usize;
                let max = word(&mut from)? as usize;
                if length > MAX_PATH_BYTES || max > MAX_FILE_BYTES {
                    return Err(invalid());
                }
                let mut path = vec![0; length];
                from.read_exact(&mut path)?;
                let (code, data) = match files.read(&path, max) {
                    Ok(data) => (0, data),
                    Err(failure) => (failure.status_code(), Vec::new()),
                };
                let size = u32::try_from(data.len()).map_err(|_| invalid())?;
                let mut answer = code.to_le_bytes().to_vec();
                answer.extend(size.to_le_bytes());
                answer.extend(data);
                to.write_all(&answer)?;
                continue;
            }
            (RETURNED, 0 | 1) => Settled::Returned(value == 1),
            (FAILED, 0..=7) => Settled::Failed(value),
            _ => return Err(invalid()),
        };
        // The child may wait for input EOF before closing its output. Close
        // our writer first, then require EOF after the sole result frame.
        drop(to);
        return if from.read(&mut tag)? == 0 {
            Ok(settled)
        } else {
            Err(invalid())
        };
    }
    Err(invalid())
}

fn word(from: &mut impl Read) -> io::Result<u32> {
    let mut bytes = [0; 4];
    from.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn result_closes_input_before_waiting_for_child_eof() {
        // The deadline makes the previous two-sided EOF wait fail rather
        // than hanging the test indefinitely. Node is required by this gate.
        let script = r#"
process.stdout.write(Buffer.from([2, 1, 0, 0, 0]), () => {
  process.stdin.resume();
  process.stdin.on('end', () => process.exit(0));
});
setTimeout(() => process.exit(9), 3000);
"#;
        let mut files = FileReadAllowlist::open(Path::new("."), &[], 0, 0).unwrap();
        assert!(matches!(
            serve(&mut policy_wasm::node(script), &[], &mut files),
            Ok(Settled::Returned(true))
        ));
    }
}
