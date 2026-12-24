//! Ordinary profile selection is not authority. The separate provisioned
//! collector reports its opaque settled observation without activating discovery.
use std::path::{Path, PathBuf};

use super::{
    append_tool_checks, base_checks, parse, report, validate_host_fact, Check, DoctorError,
    DoctorHost, DoctorOutcome, DoctorTarget,
};

pub trait OfflineProfileHost {
    fn os(&self) -> &str;
    fn arch(&self) -> &str;
    fn acquire(&self, selector: &str) -> Result<AdmittedProfile<'_>, DoctorError>;
    /// Where a tool is installed, for the report without a profile. It never
    /// runs the tool.
    fn locate(&self, _tool: &str) -> Option<PathBuf> {
        None
    }
}

/// The profile identifiers this compiler admits, as the refusals list them.
pub(super) const VALID_PROFILES: &str =
    "valid profile ids: none (this compiler admits no offline profile); run `semaprax doctor` without --profile";

/// Holds one admission for the complete report, including every tool check.
/// A selector string alone never constructs a production admission.
pub struct AdmittedProfile<'a> {
    pub selector: String,
    pub host: Box<dyn DoctorHost + 'a>,
}

pub(super) struct RealOfflineProfileHost;

impl OfflineProfileHost for RealOfflineProfileHost {
    fn os(&self) -> &str {
        std::env::consts::OS
    }

    fn arch(&self) -> &str {
        std::env::consts::ARCH
    }

    fn acquire(&self, selector: &str) -> Result<AdmittedProfile<'_>, DoctorError> {
        // Deliberately no environment, cwd, filesystem, registry or process
        // discovery. This ordinary CLI route has no provisioner-owned handoff.
        Err(DoctorError::new(format!(
            "offline profile `{selector}` is unavailable on this host; {VALID_PROFILES}"
        )))
    }

    fn locate(&self, tool: &str) -> Option<PathBuf> {
        // A file-presence lookup over absolute `PATH` entries: nothing is
        // opened or executed, and relative entries are ignored.
        let file = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
        std::env::split_paths(&std::env::var_os("PATH")?)
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join(&file))
            .find(|candidate| is_executable(candidate))
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub(super) fn validate_selector(selector: &str) -> Result<(), DoctorError> {
    let bytes = selector.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 64
        || !bytes[0].is_ascii_lowercase()
        || !bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
    {
        return Err(DoctorError::new(
            "invalid doctor profile identifier; expected [a-z][a-z0-9-]{0,63}",
        ));
    }
    Ok(())
}

pub fn run_with_profile_host(
    arguments: &[String],
    host: &dyn OfflineProfileHost,
) -> Result<DoctorOutcome, DoctorError> {
    // Complete argument validation precedes even host-fact callbacks.
    let options = parse(arguments)?;
    inspect_profile(
        host,
        options.target,
        options.json,
        !cfg!(debug_assertions),
        options.profile.as_deref(),
    )
}

pub fn inspect_profile(
    host: &dyn OfflineProfileHost,
    target: DoctorTarget,
    json: bool,
    release_build: bool,
    selector: Option<&str>,
) -> Result<DoctorOutcome, DoctorError> {
    if let Some(selector) = selector {
        validate_selector(selector)?;
    }
    let os = host.os();
    let arch = host.arch();
    let mut checks = base_checks(os, arch, release_build)?;
    let Some(selector) = selector else {
        readiness(&mut checks, host, target);
        return Ok(report(target, json, &checks));
    };
    let admitted = match host.acquire(selector) {
        Ok(admitted) => admitted,
        Err(error) => {
            unavailable(&mut checks, target, &error.to_string());
            return Ok(report(target, json, &checks));
        }
    };
    if admitted.selector != selector {
        return Err(DoctorError::new(
            "offline profile host returned a mismatched selector",
        ));
    }
    let admitted_os = admitted.host.os();
    let admitted_arch = admitted.host.arch();
    validate_host_fact("operating system", admitted_os)?;
    validate_host_fact("architecture", admitted_arch)?;
    if admitted_os != os || admitted_arch != arch {
        return Err(DoctorError::new(
            "offline profile host returned mismatched platform facts",
        ));
    }
    checks.push(Check::ok(
        "profile",
        format!("offline profile `{selector}`; checks describe this profile only"),
    ));
    append_tool_checks(&mut checks, admitted.host.as_ref(), target);
    Ok(report(target, json, &checks))
}

/// The report without a profile: what works, per capability. Only the core
/// compiler is required; a missing tool is a note naming its fix.
fn readiness(checks: &mut Vec<Check>, host: &dyn OfflineProfileHost, target: DoctorTarget) {
    checks.push(Check::ok(
        "core",
        "check, fmt, test and run need no external tool",
    ));
    let mut tool = |id, name, found: &str, missing: &str| {
        checks.push(match host.locate(name) {
            Some(path) => {
                Check::optional(id, true, format!("{name} at {} {found}", path.display()))
            }
            None => Check::optional(id, false, missing),
        });
    };
    // The contributor default is what an ordinary `doctor` runs, so it covers
    // every capability rather than the compiler's own build tool alone.
    if target != DoctorTarget::Web {
        tool(
            "native-c",
            "clang",
            "(not executed)",
            "`build --target native` needs Clang; install it and put `clang` on PATH",
        );
    }
    if target != DoctorTarget::Native {
        tool(
            "web",
            "node",
            "(not executed; version 22 or newer is required)",
            "Wasm builds work without it; to run Web output install Node.js 22 or newer and put `node` on PATH",
        );
    }
    if matches!(target, DoctorTarget::Contributor | DoctorTarget::All) {
        tool(
            "rust",
            "rustc",
            "(not executed)",
            "only contributors building the compiler need Rust 1.88 or newer; install it with rustup",
        );
    }
}

fn unavailable(checks: &mut Vec<Check>, target: DoctorTarget, reason: &str) {
    checks.push(Check::failed("profile", reason));
    let detail = "not probed: no admitted offline profile";
    if matches!(target, DoctorTarget::Native | DoctorTarget::All) {
        checks.push(Check::failed("clang", detail));
    }
    if matches!(target, DoctorTarget::Web | DoctorTarget::All) {
        checks.push(Check::failed("node", detail));
    }
    if matches!(target, DoctorTarget::Contributor | DoctorTarget::All) {
        checks.push(Check::failed("rust", detail));
    }
}
