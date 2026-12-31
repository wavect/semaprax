//! `semaprax lock <manifest> [--write|--verify|--compare <baseline.lock>]`:
//! render, write, verify, or compatibility-compare the deterministic
//! `semaprax.lock` beside a project. Rendering, verification, and comparison
//! are pure library functions; this boundary owns the only filesystem effects,
//! and each is explicit — the lock is never touched by `check`.
//!
//! `--contracts` selects the separate, opt-in `semaprax.contracts.lock`
//! instead. `check` reads that one when it exists and only warns; nothing but
//! `lock --contracts --write` writes it.

use std::path::{Path, PathBuf};

use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    self, ProjectSnapshot, CONTRACT_LOCK_FILE, MAX_CONTRACT_LOCK_BYTES, MAX_PROJECT_LOCK_BYTES,
    PROJECT_LOCK_FILE,
};

pub(crate) enum ProjectLockCliError {
    Usage(String),
    Domain(Vec<Diagnostic>),
    /// A successful comparison whose verdict is breaking: the report is printed
    /// to stdout and the command exits nonzero so a CI gate fails.
    Breaking(String),
}

enum Mode {
    Print,
    Write,
    Verify,
    Compare(PathBuf),
    EmitInterface,
    CompareInterface(PathBuf),
    Contracts(ContractMode),
}

#[derive(Clone, Copy)]
enum ContractMode {
    Print,
    Write,
    Verify,
}

const CODE_WRITE: &str = "SPX-J125";
const CODE_MISSING: &str = "SPX-J124";

/// Run the `lock` command and return the text to print on stdout.
pub(crate) fn run(arguments: &[String]) -> Result<String, ProjectLockCliError> {
    let (manifest, mode) = parse(arguments)?;
    let outcome = project::with_authenticated_project(&manifest, |snapshot| {
        snapshot.check()?;
        match &mode {
            Mode::Print => Ok(Outcome::Text(project::render_project_lock(snapshot)?)),
            Mode::Write => Ok(Outcome::Text(write_mode(snapshot)?)),
            Mode::Verify => Ok(Outcome::Text(verify_mode(snapshot)?)),
            Mode::Compare(baseline) => compare_mode(snapshot, baseline),
            Mode::EmitInterface => Ok(Outcome::Text(emit_interface_mode(snapshot)?)),
            Mode::CompareInterface(baseline) => compare_interface_mode(snapshot, baseline),
            Mode::Contracts(mode) => Ok(Outcome::Text(contracts_mode(snapshot, *mode)?)),
        }
    })
    .or_else(|errors| {
        if !matches!(mode, Mode::Print | Mode::Write | Mode::Verify)
            || !project::ProjectProgram::may_follow(&errors)
        {
            return Err(errors);
        }
        project::with_program_lock(
            &manifest,
            matches!(mode, Mode::Write),
            |path, name, lock, digest| {
                let verb = match mode {
                    Mode::Print => return Ok(Outcome::Text(lock.to_owned())),
                    Mode::Write => {
                        write_lock(path, lock)?;
                        "wrote"
                    }
                    Mode::Verify => {
                        let submitted = read_lock(path, MAX_PROJECT_LOCK_BYTES)?;
                        if submitted != lock {
                            return Err(program_mismatch(&submitted, lock));
                        }
                        "verified"
                    }
                    _ => unreachable!("only lock modes enter the program linker"),
                };
                Ok(Outcome::Text(format!(
                    "{verb} {PROJECT_LOCK_FILE} for {name} ({digest})\n"
                )))
            },
        )
        .map_err(|cause| if cause.is_empty() { errors } else { cause })
    })
    .map_err(|errors| {
        ProjectLockCliError::Domain(super::manifest_hint::hint_missing_manifest(
            errors, &manifest,
        ))
    })?;
    match outcome {
        Outcome::Text(text) => Ok(text),
        Outcome::Breaking(report) => Err(ProjectLockCliError::Breaking(report)),
    }
}

fn program_mismatch(submitted: &str, expected: &str) -> Vec<Diagnostic> {
    let foreign = || {
        vec![Diagnostic::io(
            "SPX-J124",
            "expected a semaprax.program-lock.v1 JSON object",
        )]
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(submitted) else {
        return foreign();
    };
    let expected: serde_json::Value =
        serde_json::from_str(expected).expect("rendered lock is JSON");
    if value["schema"] != expected["schema"] || !value["payload"].is_object() {
        return foreign();
    }
    let mut fields = expected["payload"]
        .as_object()
        .expect("lock payload")
        .iter()
        .filter(|(key, item)| value["payload"].get(key.as_str()) != Some(*item))
        .map(|(key, _)| key.as_str())
        .collect::<Vec<_>>();
    if fields.is_empty() {
        fields.push("envelope");
    }
    vec![Diagnostic::io(
        "SPX-J123",
        format!("joined program lock differs in {}", fields.join(", ")),
    )]
}

enum Outcome {
    Text(String),
    Breaking(String),
}

fn contracts_mode(
    snapshot: &ProjectSnapshot,
    mode: ContractMode,
) -> Result<String, Vec<Diagnostic>> {
    let path = snapshot.root().join(CONTRACT_LOCK_FILE);
    let name = snapshot.manifest().name();
    if matches!(mode, ContractMode::Verify) {
        let lock = read_lock(&path, MAX_CONTRACT_LOCK_BYTES)?;
        let comparison = project::compare_contract_lock(snapshot, &lock)?;
        if !comparison.differences().is_empty() {
            // New and unlockable declarations are context for a failure too.
            print_notes(comparison.notes());
            return Err(comparison.differences().to_vec());
        }
        return Ok(format!(
            "{}verified {CONTRACT_LOCK_FILE} for {name} ({})\n",
            noted(comparison.notes()),
            comparison.digest()
        ));
    }
    let lock = project::render_contract_lock(snapshot)?;
    if matches!(mode, ContractMode::Print) {
        print_notes(lock.unlocked());
        return Ok(lock.text().to_owned());
    }
    // An update names every locked contract it replaces. A lock that cannot be
    // compared is replaced as well: this command is the explicit request.
    let mut output = String::new();
    if let Ok(previous) = read_lock(&path, MAX_CONTRACT_LOCK_BYTES) {
        match project::compare_contract_lock(snapshot, &previous) {
            Ok(comparison) => {
                for difference in comparison.differences() {
                    let message = semaprax::diagnostic::terminal_field(&difference.message);
                    output.push_str(&format!("replaced: {message}\n"));
                }
            }
            Err(_) => output.push_str("replaced: a contract lock that could not be read\n"),
        }
    }
    write_lock(&path, lock.text())?;
    output.push_str(&noted(lock.unlocked()));
    output.push_str(&format!(
        "wrote {CONTRACT_LOCK_FILE} for {name}: {} declarations with contracts ({})\n",
        lock.declarations(),
        lock.digest()
    ));
    Ok(output)
}

fn noted(notes: &[String]) -> String {
    notes
        .iter()
        .map(|note| format!("note: {}\n", semaprax::diagnostic::terminal_field(note)))
        .collect()
}

/// Notes beside a machine-readable or failing result go to stderr.
fn print_notes(notes: &[String]) {
    eprint!("{}", noted(notes));
}

/// A Project lock pinning evidence must verify before either output format
/// can report success. The separate contract lock only supplies warnings.
pub(crate) fn check_contracts(
    snapshot: &ProjectSnapshot,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let path = snapshot.root().join(PROJECT_LOCK_FILE);
    if let Ok(lock) = read_lock(&path, MAX_PROJECT_LOCK_BYTES) {
        let pinned = serde_json::from_str::<serde_json::Value>(&lock)
            .is_ok_and(|value| !value["payload"]["evidence"].is_null());
        if pinned {
            project::verify_project_lock(snapshot, &lock)?;
        }
    }
    Ok(contract_warnings(snapshot))
}

/// What `check` says about the contract lock: nothing without one, and only
/// warnings with one. `lock --contracts --verify` is the gate.
fn contract_warnings(snapshot: &ProjectSnapshot) -> Vec<Diagnostic> {
    let path = snapshot.root().join(CONTRACT_LOCK_FILE);
    if matches!(std::fs::symlink_metadata(&path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return Vec::new();
    }
    let compared = read_lock(&path, MAX_CONTRACT_LOCK_BYTES)
        .and_then(|lock| project::compare_contract_lock(snapshot, &lock));
    match compared {
        Ok(comparison) => comparison.into_warnings(),
        Err(mut errors) => {
            for error in &mut errors {
                error.severity = semaprax::diagnostic::Severity::Warning;
            }
            errors
        }
    }
}

fn compare_mode(snapshot: &ProjectSnapshot, baseline: &Path) -> Result<Outcome, Vec<Diagnostic>> {
    let candidate = project::render_project_lock(snapshot)?;
    let base = read_lock(baseline, MAX_PROJECT_LOCK_BYTES)?;
    let compatibility = project::classify_lock_change(&base, &candidate)?;
    Ok(if compatibility.breaking() {
        Outcome::Breaking(compatibility.report().to_owned())
    } else {
        Outcome::Text(compatibility.report().to_owned())
    })
}

/// Emit the scalar WIT interface descriptor of a Project v1 project, so it can
/// be stored as a baseline for `--compare-interface`. Non-scalar profiles have
/// no scalar WIT interface and return the existing domain diagnostic.
fn emit_interface_mode(snapshot: &ProjectSnapshot) -> Result<String, Vec<Diagnostic>> {
    let descriptor = snapshot.scalar_wit_interface_v1()?.canonical_bytes();
    String::from_utf8(descriptor).map_err(|_| {
        vec![Diagnostic::io(
            CODE_MISSING,
            "scalar interface descriptor is not UTF-8",
        )]
    })
}

fn compare_interface_mode(
    snapshot: &ProjectSnapshot,
    baseline: &Path,
) -> Result<Outcome, Vec<Diagnostic>> {
    let candidate = emit_interface_mode(snapshot)?;
    let base = read_descriptor(baseline)?;
    let compatibility = project::classify_scalar_wit_change(&base, &candidate)?;
    Ok(if compatibility.breaking() {
        Outcome::Breaking(compatibility.report().to_owned())
    } else {
        Outcome::Text(compatibility.report().to_owned())
    })
}

fn write_mode(snapshot: &ProjectSnapshot) -> Result<String, Vec<Diagnostic>> {
    let lock = project::render_project_lock(snapshot)?;
    let path = snapshot.root().join(PROJECT_LOCK_FILE);
    write_lock(&path, &lock)?;
    let verified = project::verify_project_lock(snapshot, &lock)?;
    Ok(format!(
        "wrote {PROJECT_LOCK_FILE} for {} ({})\n",
        snapshot.manifest().name(),
        verified.digest()
    ))
}

/// `--verify` as a fact for a report that continues without a lock.
pub(crate) fn status(snapshot: &ProjectSnapshot) -> project::ProjectLockStatus {
    let path = snapshot.root().join(PROJECT_LOCK_FILE);
    if std::fs::symlink_metadata(&path)
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        return project::ProjectLockStatus::Missing;
    }
    match verify_mode(snapshot) {
        Ok(_) => project::ProjectLockStatus::Verified,
        Err(_) => project::ProjectLockStatus::Mismatch,
    }
}

fn verify_mode(snapshot: &ProjectSnapshot) -> Result<String, Vec<Diagnostic>> {
    let path = snapshot.root().join(PROJECT_LOCK_FILE);
    let lock = read_lock(&path, MAX_PROJECT_LOCK_BYTES)?;
    let verified = project::verify_project_lock(snapshot, &lock)?;
    Ok(format!(
        "verified {PROJECT_LOCK_FILE} for {} ({})\n",
        snapshot.manifest().name(),
        verified.digest()
    ))
}

fn parse(arguments: &[String]) -> Result<(PathBuf, Mode), ProjectLockCliError> {
    let mut manifest = None;
    let mut mode: Option<Mode> = None;
    let mut contracts = false;
    let mut index = 0usize;
    while index < arguments.len() {
        let next = match arguments[index].as_str() {
            "--write" => Mode::Write,
            "--verify" => Mode::Verify,
            "--compare" => {
                let baseline = arguments.get(index + 1).ok_or_else(|| {
                    usage("lock option `--compare` requires a baseline lock path")
                })?;
                index += 1;
                Mode::Compare(PathBuf::from(baseline))
            }
            "--emit-interface" => Mode::EmitInterface,
            "--compare-interface" => {
                let baseline = arguments.get(index + 1).ok_or_else(|| {
                    usage("lock option `--compare-interface` requires a baseline descriptor path")
                })?;
                index += 1;
                Mode::CompareInterface(PathBuf::from(baseline))
            }
            "--contracts" if !contracts => {
                contracts = true;
                index += 1;
                continue;
            }
            option if option.starts_with('-') => {
                return Err(usage(format!("unknown lock option `{option}`")))
            }
            path if manifest.is_none() => {
                manifest = Some(PathBuf::from(path));
                index += 1;
                continue;
            }
            _ => return Err(usage("lock accepts at most one manifest path")),
        };
        if mode.is_some() {
            return Err(usage(
                "lock accepts at most one of `--write`, `--verify`, `--compare`, `--emit-interface`, or `--compare-interface`",
            ));
        }
        mode = Some(next);
        index += 1;
    }
    let manifest = manifest
        .map(super::project::resolve_positional)
        .unwrap_or_else(|| PathBuf::from(super::project::DEFAULT_MANIFEST));
    let mode = mode.unwrap_or(Mode::Print);
    if !contracts {
        return Ok((manifest, mode));
    }
    let mode = match mode {
        Mode::Print => ContractMode::Print,
        Mode::Write => ContractMode::Write,
        Mode::Verify => ContractMode::Verify,
        _ => {
            return Err(usage(
                "lock option `--contracts` combines only with `--write` or `--verify`",
            ))
        }
    };
    Ok((manifest, Mode::Contracts(mode)))
}

fn read_lock(path: &Path, max_bytes: usize) -> Result<String, Vec<Diagnostic>> {
    let subject = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(PROJECT_LOCK_FILE);
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        vec![Diagnostic::io(
            CODE_MISSING,
            format!("{subject} is not present: {error}"),
        )]
    })?;
    if !metadata.is_file() || metadata.len() > max_bytes as u64 {
        return Err(vec![Diagnostic::io(
            CODE_MISSING,
            format!("{subject} must be a plain file of at most {max_bytes} bytes"),
        )]);
    }
    std::fs::read_to_string(path).map_err(|error| {
        vec![Diagnostic::io(
            CODE_MISSING,
            format!("{subject} is not readable UTF-8: {error}"),
        )]
    })
}

fn read_descriptor(path: &Path) -> Result<String, Vec<Diagnostic>> {
    let subject = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("scalar interface descriptor");
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        vec![Diagnostic::io(
            CODE_MISSING,
            format!("{subject} is not present: {error}"),
        )]
    })?;
    if !metadata.is_file()
        || metadata.len() > semaprax::project::MAX_SCALAR_WIT_DESCRIPTOR_BYTES as u64
    {
        return Err(vec![Diagnostic::io(
            CODE_MISSING,
            format!(
                "{subject} must be a plain file of at most {} bytes",
                semaprax::project::MAX_SCALAR_WIT_DESCRIPTOR_BYTES
            ),
        )]);
    }
    std::fs::read_to_string(path).map_err(|error| {
        vec![Diagnostic::io(
            CODE_MISSING,
            format!("{subject} is not readable UTF-8: {error}"),
        )]
    })
}

fn write_lock(path: &Path, lock: &str) -> Result<(), Vec<Diagnostic>> {
    if let Err(error) = super::fmt::staged_write::replace_file(path, lock.as_bytes()) {
        return Err(vec![Diagnostic::io(
            CODE_WRITE,
            format!(
                "{} could not be written: {error}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
        )]);
    }
    Ok(())
}

fn usage(message: impl Into<String>) -> ProjectLockCliError {
    ProjectLockCliError::Usage(message.into())
}
