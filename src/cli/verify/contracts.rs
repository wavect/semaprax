//! Run the embedded checker with an explicitly selected, trusted Python/Z3 installation.
//! The caller owns a private, quiescent scratch parent. No tool is selected by source.
use super::bundle::MODULES;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const USAGE: &str = "verify --contracts <file> --solver <absolute-python> --scratch <dir> [--full] [--replay <receipt>]";
const LIMIT: u64 = 4 << 20;

struct Options<'a> {
    source: &'a Path,
    solver: &'a Path,
    scratch: &'a Path,
    replay: Option<&'a Path>,
    full: bool,
}

fn parse(args: &[String]) -> Option<Options<'_>> {
    let mut args = args.iter().map(String::as_str);
    let path = |arg: &str| !arg.is_empty() && !arg.starts_with('-');
    let source = Path::new(args.next().filter(|s| path(s))?);
    let (mut solver, mut scratch, mut replay, mut full) = (None, None, None, false);
    while let Some(flag) = args.next() {
        let slot = match flag {
            "--solver" if solver.is_none() => &mut solver,
            "--scratch" if scratch.is_none() => &mut scratch,
            "--replay" if replay.is_none() => &mut replay,
            "--full" if !full => {
                full = true;
                continue;
            }
            _ => return None,
        };
        *slot = Some(Path::new(args.next().filter(|s| path(s))?));
    }
    Some(Options {
        source,
        solver: solver?,
        scratch: scratch?,
        replay,
        full,
    })
}

fn directory(parent: &Path) -> io::Result<PathBuf> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    for i in 0..64 {
        let work = parent.join(format!(".spx-verify-{}-{i}", std::process::id()));
        match builder.create(&work) {
            Ok(()) => return Ok(work),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("no private scratch slot"))
}

fn invoke(options: &Options<'_>, work: &Path) -> io::Result<(u8, Vec<u8>)> {
    for (name, contents) in MODULES {
        fs::File::create_new(work.join(name))?.write_all(contents.as_bytes())?;
    }
    let mut command = Command::new(options.solver);
    command
        .env_clear()
        .current_dir(work)
        .env("TMPDIR", work)
        .env("TEMP", work)
        .env("TMP", work)
        .args(["-I", "-B", "compiler_verify.py"])
        .arg(std::env::current_exe()?)
        .arg(std::path::absolute(options.source)?)
        .arg(if options.full { "full" } else { "summary" });
    if let Some(path) = options.replay {
        command.arg(std::path::absolute(path)?);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("piped verifier")
        .take(LIMIT + 1)
        .read_to_end(&mut output);
    if read.is_err() || output.len() as u64 > LIMIT {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    let invalid = || io::Error::other("invalid verifier response");
    if status.code() == Some(2) && output.is_empty() {
        return Ok((2, output));
    }
    if output.len() as u64 > LIMIT {
        return Err(invalid());
    }
    let value: serde_json::Value = serde_json::from_slice(&output).map_err(|_| invalid())?;
    let schema = if options.full {
        "semaprax.contract-verification.v1"
    } else {
        "semaprax.contract-summary.v1"
    };
    if value["schema"] != schema
        || value["authority"] != "none"
        || value["runtime_limits_proved"] != false
    {
        return Err(invalid());
    }
    let code = match (status.code(), value["status"].as_str()) {
        (Some(0), Some("proved")) => 0,
        (Some(3), Some("refuted")) => 3,
        (Some(4), Some("incomplete")) => 4,
        _ => return Err(invalid()),
    };
    Ok((code, output))
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let Some(options) = parse(args) else {
        eprintln!("{USAGE}");
        return Err(2);
    };
    if !options.solver.is_absolute() || !options.solver.is_file() {
        eprintln!("select a trusted absolute Python executable with z3-solver==5.5.0.0");
        return Err(2);
    }
    if !options.source.is_file() || options.replay.is_some_and(|path| !path.is_file()) {
        eprintln!("expected a source file and an optional existing receipt");
        return Err(2);
    }
    let work = std::path::absolute(options.scratch)
        .and_then(|p| directory(&p))
        .map_err(|_| {
            eprintln!("cannot create private workspace in --scratch");
            2
        })?;
    let result = invoke(&options, &work);
    // Only remove the known bundle leaves. Never recursively delete an
    // unexpected entry, including one created by an incorrect solver.
    for (name, _) in MODULES {
        match fs::remove_file(work.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => break,
        }
    }
    fs::remove_dir(&work).map_err(|_| {
        eprintln!("verifier scratch cleanup failed");
        2
    })?;
    let (code, output) = result.map_err(|_| {
        eprintln!("contract verification failed to run or returned an invalid response");
        2
    })?;
    io::stdout().write_all(&output).map_err(|_| 2)?;
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}
