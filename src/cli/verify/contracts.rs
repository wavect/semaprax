//! Run the embedded checker with an explicitly selected, trusted Python/Z3 installation.
//! The caller owns a private, quiescent scratch parent. No tool is selected by source.
use super::bundle::{archive, LOADER};
use semaprax::digest_hex::LowerHex;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[path = "../../properties/sampler.rs"]
#[allow(dead_code)]
mod sampler;

#[path = "contract_session.rs"]
mod session;

#[path = "solver_setup.rs"]
pub(crate) mod setup;

const USAGE: &str = "verify --contracts <file|semaprax.toml> --solver <absolute-python> --scratch <dir> [--full|--explain] [--session] [--replay <receipt>] [--timeout-ms N] [--list-laws | --variant-induction | --record-rank FUNCTION_ID FIELD_ID ...] [--exercise [--exercise-limit N] [--exercise-seed N] | --faults MANIFEST] [--strict-coverage]\nverify --contracts --batch <file> <file>... --full --solver <absolute-python> --scratch <dir> [--replay <receipt>] [--timeout-ms N]";
const LIMIT: u64 = 4 << 20;
const SNAPSHOT: &str = "compiler.snapshot";

struct Options<'a> {
    source: &'a Path,
    // Empty for a single source. Batch order is part of the receipt.
    batch: Vec<&'a Path>,
    solver: &'a Path,
    scratch: &'a Path,
    replay: Option<&'a Path>,
    projection: &'static str,
    timeout: Duration,
    session: bool,
    list_laws: bool,
    variant_induction: bool,
    exercise: Option<(u8, bool)>,
    exercise_seed: Option<u64>,
    faults: Option<(&'a Path, bool)>,
    record_ranks: Vec<(&'a str, &'a str)>,
}

fn parse(args: &[String]) -> Option<Options<'_>> {
    let mut args = args.iter().map(String::as_str).peekable();
    let path = |arg: &str| !arg.is_empty() && !arg.starts_with('-');
    let first = args.next()?;
    let mut batch = Vec::new();
    let source = if first == "--batch" {
        while let Some(file) = args.peek().copied().filter(|s| path(s)) {
            let file = Path::new(file);
            if batch.len() >= 64 || file.ends_with("semaprax.toml") || batch.contains(&file) {
                return None;
            }
            batch.push(file);
            args.next();
        }
        if batch.len() < 2 {
            return None;
        }
        batch[0]
    } else {
        if !path(first) {
            return None;
        }
        Path::new(first)
    };
    let (mut solver, mut scratch, mut replay) = (None, None, None);
    let mut projection = "summary";
    let mut timeout = None;
    let mut list_laws = false;
    let mut session = false;
    let mut variant_induction = false;
    let mut faults = None;
    let (mut exercise, mut strict, mut limit) = (false, false, None);
    let mut exercise_seed = None;
    let mut record_ranks = Vec::new();
    while let Some(flag) = args.next() {
        let slot = match flag {
            "--session" if !session => {
                session = true;
                continue;
            }
            "--variant-induction" if !variant_induction => {
                variant_induction = true;
                continue;
            }
            "--exercise" if !exercise => {
                exercise = true;
                continue;
            }
            "--strict-coverage" if !strict => {
                strict = true;
                continue;
            }
            "--exercise-limit" if limit.is_none() => {
                let raw = args.next()?;
                if !raw.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                limit = Some(raw.parse::<u8>().ok().filter(|n| (1..=128).contains(n))?);
                continue;
            }
            "--exercise-seed" if exercise_seed.is_none() => {
                let raw = args.next()?;
                if raw.is_empty()
                    || (raw.len() > 1 && raw.starts_with('0'))
                    || !raw.bytes().all(|b| b.is_ascii_digit())
                {
                    return None;
                }
                exercise_seed = Some(raw.parse::<u64>().ok()?);
                continue;
            }
            "--list-laws" if !list_laws && record_ranks.is_empty() => {
                list_laws = true;
                continue;
            }
            "--record-rank" if !list_laws => {
                let function = args.next().filter(|s| path(s))?;
                let field = args.next().filter(|s| path(s))?;
                if record_ranks.len() >= 32 * 8 || record_ranks.contains(&(function, field)) {
                    return None;
                }
                record_ranks.push((function, field));
                continue;
            }
            "--faults" if faults.is_none() => &mut faults,
            "--solver" if solver.is_none() => &mut solver,
            "--scratch" if scratch.is_none() => &mut scratch,
            "--replay" if replay.is_none() => &mut replay,
            "--full" | "--explain" if projection == "summary" => {
                projection = if flag == "--full" { "full" } else { "explain" };
                continue;
            }
            "--timeout-ms" if timeout.is_none() => {
                let raw = args.next()?;
                if !raw.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let ms = raw.parse::<u64>().ok()?;
                if !(1..=300_000).contains(&ms) {
                    return None;
                }
                timeout = Some(Duration::from_millis(ms));
                continue;
            }
            _ => return None,
        };
        *slot = Some(Path::new(args.next().filter(|s| path(s))?));
    }
    if (!batch.is_empty()
        && (session
            || projection != "full"
            || faults.is_some()
            || exercise
            || list_laws
            || variant_induction
            || !record_ranks.is_empty()))
        || (session
            && (projection != "full"
                || source.ends_with("semaprax.toml")
                || replay.is_some()
                || exercise
                || faults.is_some()
                || variant_induction
                || list_laws
                || !record_ranks.is_empty()))
        || (variant_induction
            && (list_laws
                || faults.is_some()
                || !record_ranks.is_empty()
                || source.ends_with("semaprax.toml")))
        || (!exercise && (limit.is_some() || exercise_seed.is_some()))
        || (strict && !exercise && faults.is_none())
        || (exercise && list_laws)
        || (faults.is_some() && (exercise || list_laws || !record_ranks.is_empty()))
    {
        return None;
    }
    Some(Options {
        session,
        exercise: exercise.then_some((limit.unwrap_or(32), strict)),
        exercise_seed,
        faults: faults.map(|file| (file, strict)),
        source,
        batch,
        solver: solver?,
        scratch: scratch?,
        replay,
        projection,
        timeout: timeout.unwrap_or(Duration::from_secs(120)),
        list_laws,
        variant_induction,
        record_ranks,
    })
}

fn directory(parent: &Path) -> io::Result<PathBuf> {
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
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

// Wait for EOF on both channels before reaping the leader. On Unix this
// keeps its process group ID reserved even when a descendant holds a pipe.
fn collect(child: &mut Child, deadline: Instant) -> io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let (send, receive) = mpsc::channel();
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().expect("piped verifier stdout")),
        Box::new(child.stderr.take().expect("piped verifier stderr")),
    ];
    for (index, pipe) in pipes.into_iter().enumerate() {
        let sender = send.clone();
        let limit = [LIMIT, 64 << 10][index];
        std::thread::Builder::new().spawn(move || {
            let mut bytes = Vec::new();
            let result = pipe
                .take(limit + 1)
                .read_to_end(&mut bytes)
                .and_then(|len| {
                    if len as u64 > limit {
                        Err(io::Error::other("verifier output limit"))
                    } else {
                        Ok((index, bytes))
                    }
                });
            let _ = sender.send(result);
        })?;
    }
    drop(send);
    let mut output = [Vec::new(), Vec::new()];
    let expired = || io::Error::new(io::ErrorKind::TimedOut, "verifier deadline");
    for _ in 0..2 {
        let left = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(expired)?;
        let (index, data) = receive.recv_timeout(left).map_err(|_| expired())??;
        output[index] = data;
    }
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            let [stdout, stderr] = output;
            return Ok((status, stdout, stderr));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err(expired())
}

fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        use rustix::process::{kill_process_group, Pid, Signal};
        let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

const ARCHIVE: &str = "verifier.bundle";
const ENTRY: &str = "entry.spx";
const BINDING: &str = "project.json";
const DRAWS: &str = "exercise-draws.bin";

fn invoke(
    options: &Options<'_>,
    work: &Path,
    project: Option<(&str, &serde_json::Value)>,
) -> io::Result<(u8, Vec<u8>)> {
    // One file replaces a create, two inventory reads, an import and an unlink
    // for every module. The loader refuses bytes that miss this digest.
    let archive_digest = {
        let bytes = archive();
        fs::File::create_new(work.join(ARCHIVE))?.write_all(&bytes)?;
        format!("sha256:{:x}", LowerHex(Sha256::digest(&bytes)))
    };
    let draws_digest = if let Some(seed) = options.exercise_seed {
        // Bound the input independently of source size. A function uses the
        // stream indexed by its first available execution slot.
        let mut draws = Vec::with_capacity(128 * 32 * 8 * 8);
        for slot in 0..128 {
            let mut states = [0u64; 8];
            for (column, state) in states.iter_mut().enumerate() {
                *state = sampler::parameter_stream_seed(seed, slot, column);
            }
            for _ in 0..32 {
                for state in &mut states {
                    draws.extend_from_slice(&sampler::splitmix64(state).to_le_bytes());
                }
            }
        }
        fs::File::create_new(work.join(DRAWS))?.write_all(&draws)?;
        Some(format!("sha256:{:x}", LowerHex(Sha256::digest(&draws))))
    } else {
        None
    };
    let compiler = std::env::current_exe()?;
    // On APFS, std::fs::copy can clone the file without writing a full
    // executable on every editor launch. Only the original is ever run.
    // The worker unlinks the private copy and checks all live bytes.
    #[cfg(target_os = "macos")]
    if options.session || !options.batch.is_empty() {
        use std::os::unix::fs::PermissionsExt;
        let size = fs::metadata(&compiler)?.len();
        if (1..=320 << 20).contains(&size) {
            let path = work.join(SNAPSHOT);
            if fs::copy(&compiler, &path)? != size {
                return Err(io::Error::other("compiler snapshot size drift"));
            }
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
    }
    let mut command = Command::new(options.solver);
    command
        .env_clear()
        .current_dir(work)
        .env("TMPDIR", work)
        .env("TEMP", work)
        .env("TMP", work)
        .args(["-I", "-B", "-c", LOADER, ARCHIVE, archive_digest.as_str()])
        .arg(if !options.batch.is_empty() {
            "compiler_batch.py"
        } else if options.session {
            "compiler_session.py"
        } else {
            "compiler_verify.py"
        })
        .arg(compiler);
    if !options.batch.is_empty() {
        command.arg(
            options
                .replay
                .map(std::path::absolute)
                .transpose()?
                .unwrap_or_default(),
        );
        for path in &options.batch {
            command.arg(std::path::absolute(path)?);
        }
    } else if let Some((source, binding)) = project {
        fs::File::create_new(work.join(ENTRY))?.write_all(source.as_bytes())?;
        writeln!(fs::File::create_new(work.join(BINDING))?, "{binding}")?;
        command.arg(work.join(ENTRY));
    } else {
        command.arg(std::path::absolute(options.source)?);
    }
    if !options.session && options.batch.is_empty() {
        command.arg(options.projection);
        if let Some(path) = options.replay {
            command.arg(std::path::absolute(path)?);
        }
    }
    if project.is_some() {
        command.arg("--project-binding").arg(work.join(BINDING));
    }
    if let Some((file, strict)) = options.faults {
        command.arg("--faults").arg(std::path::absolute(file)?);
        if strict {
            command.arg("--strict-coverage");
        }
    }
    if let Some((limit, strict)) = options.exercise {
        command.arg("--exercise").arg(limit.to_string());
        if let Some(seed) = options.exercise_seed {
            command.arg("--exercise-seed").arg(seed.to_string());
        }
        if strict {
            command.arg("--strict-coverage");
        }
    }
    if options.variant_induction {
        command.arg("--variant-induction");
    }
    if options.list_laws {
        command.arg("--list-laws");
    }
    for (function, field) in &options.record_ranks {
        command.args(["--record-rank", *function, *field]);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    if options.session {
        return session::run(&mut command, options.timeout);
    }
    let deadline = Instant::now() + options.timeout;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (status, output, errors) =
        collect(&mut child, deadline).inspect_err(|_| stop(&mut child))?;
    io::stderr().write_all(&errors)?;
    let invalid = || io::Error::other("invalid verifier response");
    if status.code() == Some(2) && output.is_empty() {
        return Ok((2, output));
    }
    if output.len() as u64 > LIMIT {
        return Err(invalid());
    }
    let value: serde_json::Value = serde_json::from_slice(&output).map_err(|_| invalid())?;
    if let Some((_, binding)) = project {
        if &value["project"] != binding {
            return Err(invalid());
        }
    }
    let schema = if !options.batch.is_empty() {
        let modules = value["modules"].as_array().ok_or_else(invalid)?;
        if modules.len() != options.batch.len() {
            return Err(invalid());
        }
        let mut overall = "proved";
        for (row, path) in modules.iter().zip(&options.batch) {
            let absolute = std::path::absolute(path)?;
            let bytes = absolute.to_str().ok_or_else(invalid)?.as_bytes();
            let receipt = &row["receipt"];
            if row["path_digest"] != format!("sha256:{:x}", LowerHex(Sha256::digest(bytes)))
                || receipt["schema"] != "semaprax.contract-verification.v1"
                || receipt["authority"] != "none"
                || receipt["runtime_limits_proved"] != false
            {
                return Err(invalid());
            }
            match receipt["status"].as_str() {
                Some("refuted") => overall = "refuted",
                Some("incomplete") if overall == "proved" => overall = "incomplete",
                Some("proved" | "incomplete") => {}
                _ => return Err(invalid()),
            }
        }
        if value["status"] != overall {
            return Err(invalid());
        }
        "semaprax.contract-batch.v1"
    } else if let Some((_, strict)) = options.faults {
        let report = &value["faults"];
        if report["strict"] != strict
            || !matches!(report["status"].as_str(), Some("passed" | "incomplete"))
            || !report["trials"]
                .as_array()
                .is_some_and(|rows| (1..=32).contains(&rows.len()))
            || !report["uncovered"].is_array()
            || (report["status"] == "passed") != (value["status"] == "proved")
            || (strict
                && report["status"] == "passed"
                && report["uncovered"] != serde_json::json!([]))
        {
            return Err(invalid());
        }
        if options.projection == "full" {
            "semaprax.contract-fault-report.v1"
        } else {
            "semaprax.contract-fault-summary.v1"
        }
    } else if let Some((limit, strict)) = options.exercise {
        let report = &value["exercise"];
        let seeded = match options.exercise_seed {
            Some(seed) => {
                report["seed"].as_str() == Some(seed.to_string().as_str())
                    && report["sampling"] == "property-splitmix64-v1"
            }
            None => {
                report.get("seed").is_none()
                    && report.get("sampling").is_none()
                    && report.get("draws").is_none()
            }
        };
        if report["engine"] != "interpreter"
            || !seeded
            || report.get("draws").and_then(serde_json::Value::as_str) != draws_digest.as_deref()
            || report["limit"] != limit
            || report["strict"] != strict
            || !matches!(
                report["status"].as_str(),
                Some("passed" | "partial" | "contradicted")
            )
            || (report["status"] == "contradicted" && value["status"] != "refuted")
            || (strict && report["status"] == "partial" && value["status"] == "proved")
        {
            return Err(invalid());
        }
        if options.projection == "full" {
            "semaprax.contract-exercise.v1"
        } else {
            "semaprax.contract-exercise-summary.v1"
        }
    } else if options.list_laws {
        if value["engine"] != "list_laws" {
            return Err(invalid());
        }
        if options.projection == "full" {
            "semaprax.list-law-verification.v1"
        } else {
            "semaprax.list-law-summary.v1"
        }
    } else {
        match (project.is_some(), options.projection == "full") {
            (true, true) => "semaprax.project-contract-verification.v1",
            (true, false) => "semaprax.project-contract-summary.v1",
            (false, true) => "semaprax.contract-verification.v1",
            (false, false) => "semaprax.contract-summary.v1",
        }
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

/// Release the projection only after the project and lock rechecks succeed.
pub(crate) fn source(args: &[String]) -> Result<(), u8> {
    let usage = || {
        eprintln!("verify --contract-source <semaprax.toml>");
        2
    };
    let [path] = args else { return Err(usage()) };
    let manifest = Path::new(path);
    if path.starts_with('-') || manifest.file_name().is_none_or(|s| s != "semaprax.toml") {
        return Err(usage());
    }
    let mut output = semaprax::project::with_locked_contract_source(manifest, |source, project| {
        serde_json::to_vec(&serde_json::json!({
            "schema": "semaprax.contract-source.v1", "authority": "none",
            "source": source, "project": project,
        }))
    })
    .map_err(|errors| {
        for error in errors {
            eprintln!("{}: {}", error.code, error.message);
        }
        2
    })?
    .map_err(|_| 2)?;
    output.push(b'\n');
    if output.len() as u64 > LIMIT {
        eprintln!("contract source exceeds output limit");
        return Err(2);
    }
    io::stdout().write_all(&output).map_err(|_| 2)
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let Some(options) = parse(args) else {
        eprintln!("{USAGE}");
        return Err(2);
    };
    if !options.solver.is_absolute() || !options.solver.is_file() {
        eprintln!("select a trusted absolute Python executable with z3-solver==5.5.0.0; diagnose it with verify --check-solver <absolute-python>");
        return Err(2);
    }
    if !options.source.is_file()
        || options.batch.iter().any(|p| !p.is_file())
        || options.replay.is_some_and(|path| !path.is_file())
    {
        eprintln!("expected a source file and an optional existing receipt");
        return Err(2);
    }
    let work = std::path::absolute(options.scratch)
        .and_then(|p| directory(&p))
        .map_err(|_| {
            eprintln!("cannot create private workspace in --scratch");
            2
        })?;
    let locked = options
        .source
        .file_name()
        .is_some_and(|s| s == "semaprax.toml");
    let result = if locked {
        let operation = |source: &str, binding: &serde_json::Value| {
            invoke(&options, &work, Some((source, binding)))
        };
        if options.list_laws {
            semaprax::project::with_locked_list_law_source(options.source, operation)
        } else {
            semaprax::project::with_locked_contract_source(options.source, operation)
        }
        .unwrap_or_else(|errors| {
            for error in errors {
                eprintln!("{}: {}", error.code, error.message);
            }
            Ok((2, Vec::new()))
        })
    } else {
        invoke(&options, &work, None)
    };
    // Only remove the known leaves. Never recursively delete an
    // unexpected entry, including one created by an incorrect solver.
    for name in [ARCHIVE]
        .into_iter()
        .chain([ENTRY, BINDING].into_iter().filter(|_| locked))
        .chain(options.exercise_seed.map(|_| DRAWS))
        .chain(
            (cfg!(target_os = "macos") && (options.session || !options.batch.is_empty()))
                .then_some(SNAPSHOT),
        )
    {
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
    let (code, output) = result.map_err(|error| {
        if error.kind() == io::ErrorKind::TimedOut {
            eprintln!("contract verification exceeded its deadline");
        } else {
            eprintln!("contract verification failed to run or returned an invalid response");
        }
        2
    })?;
    io::stdout().write_all(&output).map_err(|_| 2)?;
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}
