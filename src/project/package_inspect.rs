//! Read a single authenticated, locked external package closure. No discovery.
mod declarations;

use super::{
    external_dependencies, program_link, verify_project_lock, with_authenticated_project, HeldFile,
    ProjectManifest, ProjectProgram, MAX_PROJECT_LOCK_BYTES, PROJECT_LOCK_FILE,
};
use crate::diagnostic::Diagnostic;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// Inspect the current lock and its verified, installed external subjects.
/// A caller receives no file handles, publication rights or proof of contracts.
pub fn inspect_packages(manifest: &Path, provider: Option<&str>) -> Result<Value, Vec<Diagnostic>> {
    with_authenticated_project(manifest, |snapshot| {
        snapshot.check()?;
        let mut lock = HeldFile::open(
            snapshot.root().join(PROJECT_LOCK_FILE),
            MAX_PROJECT_LOCK_BYTES,
        )?;
        let verified = verify_project_lock(snapshot, &lock.utf8()?)?;
        let sources = snapshot.sources().iter().map(|s| (s.path(), s.source()));
        let result = report(
            snapshot.manifest(),
            sources,
            &snapshot.installed,
            verified.digest(),
            provider,
        );
        lock.recheck()?;
        result
    })
    .or_else(|errors| {
        if ProjectProgram::may_follow(&errors) {
            program_link::inspect_packages(manifest, provider)
        } else {
            Err(errors)
        }
    })
}

pub(super) fn report<'a>(
    manifest: &ProjectManifest,
    sources: impl Iterator<Item = (&'a str, &'a str)>,
    installed: &[external_dependencies::Installed],
    lock_digest: &str,
    provider: Option<&str>,
) -> Result<Value, Vec<Diagnostic>> {
    let missing = || {
        vec![Diagnostic::io(
            "SPX-J102",
            "package inspection source inventory changed",
        )]
    };
    let sources: BTreeMap<_, _> = sources.collect();
    let own = manifest
        .sources()
        .iter()
        .map(|path| sources.get(path.as_str()).copied().ok_or_else(missing))
        .collect::<Result<Vec<_>, _>>()?;
    let mut aliases = declarations::aliases(&own)?;
    let mut packages = Vec::new();
    let mut exports = None;
    let targets = external_dependencies::targets(manifest);
    for subject in installed {
        let name = subject.coordinate.package.as_str();
        let direct = manifest
            .dependencies()
            .iter()
            .find(|row| row.name() == name);
        let path = external_dependencies::dependency_path(&subject.subject_digest);
        let source = sources.get(path.as_str()).ok_or_else(missing)?;
        if Some(name) == provider {
            exports = Some(declarations::exports(source)?);
        }
        let requires: Vec<_> = subject.dependencies.iter().map(|d| &d.package).collect();
        let ranges: BTreeMap<_, _> = subject
            .dependencies
            .iter()
            .map(|d| (&d.package, &d.range))
            .collect();
        packages.push(json!({
            "name":name, "version":subject.coordinate.version, "subject_digest":subject.subject_digest,
            "direct":direct.is_some(),"range":direct.map(|row| row.range()),
            "requires":requires,"ranges":ranges,"targets":targets,"availability":subject.targets,
            "capabilities":subject.capabilities,"aliases":aliases.remove(name).unwrap_or_default()
        }));
    }
    if provider.is_some() && exports.is_none() {
        return Err(vec![Diagnostic::io(
            "SPX-J126",
            "provider is not an installed external package in this lock",
        )]);
    }
    Ok(
        json!({"schema":"semaprax.package-inspect.v1","lock_digest":lock_digest,
        "project":manifest.name(),"packages":packages,"provider":provider,"exports":exports.unwrap_or_default()}),
    )
}
