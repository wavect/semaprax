//! Execute only the in-memory output of the policy-aware line command emitter.
//! The child gets a framed invocation on a private pipe, never the caller's stdin.
use std::io::{self, Write};
use std::process::{Command, Stdio};

use super::{HostedCommandInput, Transcript, MAX_INPUT};

const RUNNER: &str = include_str!("policy_wasm.cjs");

pub(super) fn execute(
    bytes: &[u8],
    entry: &str,
    input: &HostedCommandInput,
    clock_ms: Option<i64>,
) -> io::Result<Transcript> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let metadata = serde_json::to_vec(&(entry, &input.arguments, clock_ms))?;
    let lengths = [metadata.len(), bytes.len()].map(|n| u32::try_from(n).map(u32::to_le_bytes));
    let [Ok(header), Ok(module)] = lengths else {
        return Err(invalid());
    };
    let mut child = node(RUNNER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = (|| {
        let mut pipe = child.stdin.take().ok_or_else(invalid)?;
        for part in [&header[..], &module[..], &metadata, bytes, &input.stdin] {
            pipe.write_all(part)?;
        }
        Ok::<(), io::Error>(())
    })();
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err(invalid());
    }
    decode(&output.stdout)
}

/// Resolve the operator's Node installation without forwarding NODE_OPTIONS,
/// a user's preload hooks, home directory or other ambient configuration.
pub(super) fn node(runner: &str) -> Command {
    let mut command = Command::new("node");
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default());
    // Windows may need the system directory for process startup. Keep the
    // rest of the environment cleared, including Node's preload options.
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command.args(["--input-type=commonjs", "--eval", runner]);
    command
}

fn decode(frame: &[u8]) -> io::Result<Transcript> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    // The host releases a single envelope only after checking every status
    // and settling the owned byte arena. Validate both lengths before either write.
    let [matched @ (0 | 1), a, b, c, d, e, f, g, h, data @ ..] = frame else {
        return Err(invalid());
    };
    let stdout = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
    let stderr = u32::from_le_bytes([*e, *f, *g, *h]) as usize;
    if data.len() > MAX_INPUT || stdout.checked_add(stderr) != Some(data.len()) {
        return Err(invalid());
    }
    let (out, err) = data.split_at(stdout);
    Ok(Transcript {
        matched: *matched == 1,
        stdout: out.to_vec(),
        stderr: err.to_vec(),
    })
}
