//! Offline advisory audit of one current lock, and the optional gate that new
//! resolutions and updates apply. Nothing here writes, fetches or reads a clock.
use super::source_catalog::{digest, is_pin};
use super::source_install::errors;
use super::source_stage::read_input;
use super::update::read_bound;
use semaprax::package_lock_v3::{verify_dependency_subject, MAX_SUBJECT_BYTES};
use semaprax::package_registry::trust::advisory::{
    verify, Advisories, AdvisoryCheckpoint, Verdict,
};
use semaprax::package_registry::trust::InstalledRoot;
use semaprax::project::{with_locked_package_inputs, PROJECT_LOCK_FILE};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::Path;

const MAX: usize = 1024 * 1024;
const USAGE: &str =
    "expected package audit PROJECT --advisories DIR --root-pin sha256:HEX --at N [--first-use]";
/// Exit statuses of a completed audit that is not clear. Refusals exit with 1.
const AFFECTED: u8 = 3;
const UNKNOWN: u8 = 4;

/// Only a name that does not exist is absent. Any other problem is an error.
fn optional(dir: &Path, name: &str) -> Result<Option<String>, String> {
    match std::fs::symlink_metadata(dir.join(name)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => utf8(read_input(dir, name, MAX)?).map(Some),
    }
}

fn utf8(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| "advisory input is not UTF-8".into())
}

fn load(dir: &str, pin: &str, at: u64, first_use: bool) -> Result<Advisories, String> {
    let dir = std::path::absolute(dir).map_err(|_| "invalid advisory directory")?;
    let bytes = read_input(&dir, "root.json", MAX)?;
    if digest(&bytes) != pin {
        return Err("advisory root differs from its independent pin".into());
    }
    let root = InstalledRoot::from_independently_installed_bytes(&utf8(bytes)?)
        .map_err(|e| errors(vec![e]))?;
    let checkpoint = match (optional(&dir, "checkpoint.json")?, first_use) {
        (Some(bytes), false) => {
            AdvisoryCheckpoint::from_trusted_bytes(&bytes).map_err(|e| errors(vec![e]))?
        }
        (None, true) => AdvisoryCheckpoint::first_use(&root),
        (Some(_), true) => return Err("an advisory checkpoint exists, omit --first-use".into()),
        (None, false) => {
            return Err(
                "advisory checkpoint is missing, restore it or audit a new installation with --first-use"
                    .into(),
            )
        }
    };
    let mut feeds = Vec::new();
    for role in root.publisher_roles() {
        if let Some(bytes) = optional(&dir, &format!("advisories-{role}.json"))? {
            feeds.push((role, bytes));
        }
    }
    let feeds: Vec<_> = feeds.iter().map(|(r, b)| (*r, b.as_str())).collect();
    verify(&root, &checkpoint, at, &feeds).map_err(|e| errors(vec![e]))
}

fn row(name: &str, version: &str, verdict: &Verdict) -> Value {
    json!({"name":name,"version":version,"status":verdict.status,"metadata":verdict.metadata,
        "advisories":verdict.advisories,"replacement":verdict.replacement})
}

fn run(args: &[String]) -> Result<(Value, u8), String> {
    let (project, dir, pin, at, first_use) = match args {
        [project, a, dir, p, pin, t, at, rest @ ..]
            if a == "--advisories" && p == "--root-pin" && t == "--at" =>
        {
            match rest {
                [] => (project, dir, pin, at, false),
                [flag] if flag == "--first-use" => (project, dir, pin, at, true),
                _ => return Err(USAGE.into()),
            }
        }
        _ => return Err(USAGE.into()),
    };
    if project.is_empty() || project.starts_with('-') || dir.is_empty() || !is_pin(pin) {
        return Err(USAGE.into());
    }
    let at = at
        .parse::<u64>()
        .ok()
        .filter(|n| n.to_string() == *at)
        .ok_or(USAGE)?;
    let advisories = load(dir, pin, at, first_use)?;
    let root = std::path::absolute(project).map_err(|_| "invalid project directory")?;
    let (lock, packages) =
        with_locked_package_inputs(&root.join("semaprax.toml"), |manifest, inputs| {
            let mut rows = Vec::new();
            for (scope, sources, direct) in [
                (
                    "production",
                    manifest.dependency_sources(),
                    manifest.dependencies(),
                ),
                (
                    "test",
                    manifest.test_dependency_sources(),
                    manifest.test_dependencies(),
                ),
            ] {
                for source in sources {
                    let bytes = read_bound(&root, inputs, source.path(), MAX_SUBJECT_BYTES)?;
                    let subject = verify_dependency_subject(&utf8(bytes)?)
                        .map_err(|_| "invalid locked package")?;
                    let (name, version) = (subject.coordinate.package, subject.coordinate.version);
                    let mut value = row(&name, &version, &advisories.judge(&name, &version));
                    value["scope"] = json!(scope);
                    value["direct"] = json!(direct.iter().any(|d| d.name() == name));
                    rows.push(value);
                }
            }
            let lock = inputs.get(PROJECT_LOCK_FILE).cloned();
            Ok::<_, String>((lock.ok_or("missing project lock")?, rows))
        })
        .map_err(errors)??;
    let any = |names: &[&str]| {
        packages
            .iter()
            .any(|p| p["status"].as_str().is_some_and(|s| names.contains(&s)))
    };
    let (status, code) = if any(&["withdrawn", "affected"]) {
        ("affected", AFFECTED)
    } else if any(&["unknown"]) {
        ("unknown", UNKNOWN)
    } else {
        ("clear", 0)
    };
    let report = json!({"schema":"semaprax.package-audit.v1","status":status,"root":pin,"at":at,
        "lock":lock,"packages":packages,"checkpoint":advisories.checkpoint().canonical_bytes()});
    Ok((report, code))
}

pub(crate) fn audit(args: &[String]) -> Result<(), u8> {
    let (report, code) = run(args).map_err(|message| {
        eprintln!(
            "SPX-J126: {}",
            semaprax::diagnostic::terminal_field(&message)
        );
        1u8
    })?;
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{report}")
        .and_then(|()| stdout.flush())
        .map_err(|_| {
            eprintln!("cannot write package audit");
            1u8
        })?;
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}

/// An operator's request to check a resolution against advisories.
pub(super) struct Gate {
    dir: String,
    pin: String,
}

impl Gate {
    /// Remove `--advisories DIR --root-pin PIN` from the remaining options.
    pub(super) fn take(options: &[String]) -> Result<(Vec<String>, Option<Self>), String> {
        let Some(start) = options.iter().position(|o| o == "--advisories") else {
            return Ok((options.to_vec(), None));
        };
        match options.get(start..start + 4) {
            Some([_, dir, flag, pin]) if flag == "--root-pin" && !dir.is_empty() && is_pin(pin) => {
                let mut rest = options[..start].to_vec();
                rest.extend_from_slice(&options[start + 4..]);
                let gate = Self {
                    dir: dir.clone(),
                    pin: pin.clone(),
                };
                Ok((rest, Some(gate)))
            }
            _ => Err("expected --advisories DIR --root-pin sha256:HEX".into()),
        }
    }

    /// Every newly selected version must be clear. Versions in `held` were
    /// already locked: they are reported, so one fix need not fix everything.
    pub(super) fn admit<'a>(
        &self,
        at: u64,
        selected: impl Iterator<Item = (&'a String, &'a String)>,
        held: &BTreeSet<(String, String)>,
    ) -> Result<Value, String> {
        let advisories = load(&self.dir, &self.pin, at, false)?;
        let mut rows = Vec::new();
        for (name, version) in selected {
            let verdict = advisories.judge(name, version);
            if verdict.status != "clear" && !held.contains(&(name.clone(), version.clone())) {
                return Err(format!(
                    "advisory policy refuses {name}@{version}: {}, metadata {}",
                    verdict.status, verdict.metadata
                ));
            }
            rows.push(row(name, version, &verdict));
        }
        Ok(
            json!({"root":self.pin,"checkpoint":advisories.checkpoint().canonical_bytes(),"packages":rows}),
        )
    }
}
