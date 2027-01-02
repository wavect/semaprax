//! Diagnose a selected solver, or install one offline from a pinned local wheel.
//! The embedded script does the work with the Python the caller names. Every
//! outcome is one JSON report on stdout: exit 0 when ready and 2 otherwise.
use super::{collect, stop};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SCRIPT: &str = include_str!("../../../scripts/solver_setup.py");
const BOOT: &str = "import sys; s = sys.argv.pop(1); exec(compile(s, 'solver_setup.py', 'exec'), {'__name__': '__main__', 'SOURCE': s})";
const SCHEMA: &str = "semaprax.solver-setup.v1";
const USAGE: &str = "verify --check-solver <absolute-python>\nverify --install-solver <absolute-wheel> --sha256 <hex> --python <absolute-python> --out <new-absolute-dir>";

fn refused(action: &str, code: &str, detail: &str, next: &str) -> Vec<u8> {
    let mut output = serde_json::json!({
        "schema": SCHEMA, "authority": "none", "proof_coverage": "not_assessed",
        "action": action, "status": "refused", "code": code, "detail": detail,
        "next_action": next, "required_package": "z3-solver==5.5.0.0", "host": null,
    })
    .to_string()
    .into_bytes();
    output.push(b'\n');
    output
}

fn invoke(python: &Path, action: &str, operands: &[&str], limit: u64) -> io::Result<(u8, Vec<u8>)> {
    let mut command = Command::new(python);
    command
        .env_clear()
        .args(["-I", "-B", "-c", BOOT, SCRIPT, action])
        .args(operands)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    let deadline = Instant::now() + Duration::from_secs(limit);
    let mut child = command.spawn()?;
    let (status, output, errors) =
        collect(&mut child, deadline).inspect_err(|_| stop(&mut child))?;
    io::stderr().write_all(&errors)?;
    let invalid = || io::Error::other("invalid solver response");
    let value: serde_json::Value = serde_json::from_slice(&output).map_err(|_| invalid())?;
    if value["schema"] != SCHEMA || value["authority"] != "none" || value["action"] != action {
        return Err(invalid());
    }
    match (status.code(), value["status"].as_str()) {
        (Some(0), Some("ready")) => Ok((0, output)),
        (Some(2), Some("refused")) => Ok((2, output)),
        _ => Err(invalid()),
    }
}

fn execute(python: &str, action: &str, operands: &[&str], limit: u64) -> Result<(), u8> {
    let path = Path::new(python);
    let (code, output) = if !path.is_absolute() || !path.is_file() {
        let next = "Pass the absolute path of an existing Python executable you trust.";
        let detail = "the selected Python is missing or its path is relative";
        (2, refused(action, "python_missing", detail, next))
    } else {
        invoke(path, action, operands, limit).unwrap_or_else(|error| {
            let (code, detail) = if error.kind() == io::ErrorKind::TimedOut {
                ("timeout", "the selected Python exceeded its deadline")
            } else {
                (
                    "python_failed",
                    "the selected Python returned no valid report",
                )
            };
            let next = if action == "install" {
                "Remove an unfinished --out directory, then retry with a trusted CPython 3.13."
            } else {
                "Select a working, trusted CPython 3.11 or newer and check it again."
            };
            (2, refused(action, code, detail, next))
        })
    };
    io::stdout().write_all(&output).map_err(|_| 2)?;
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let value = |s: &str| !s.is_empty() && !s.starts_with('-');
    match args.as_slice() {
        ["--check-solver", python] if value(python) => execute(python, "check", &[], 60),
        ["--install-solver", wheel, "--sha256", pin, "--python", python, "--out", out]
            if [wheel, pin, python, out].into_iter().all(|s| value(s)) =>
        {
            execute(python, "install", &[*wheel, *pin, *out], 120)
        }
        _ => {
            eprintln!("{USAGE}");
            Err(2)
        }
    }
}

pub(crate) fn accepts(args: &[String]) -> bool {
    matches!(
        args.get(1).map(String::as_str),
        Some("--check-solver" | "--install-solver")
    )
}
