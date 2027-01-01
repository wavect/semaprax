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
    with_locked(manifest, |view| report(view, provider))
}

pub(super) struct View<'a> {
    pub manifest: &'a ProjectManifest,
    pub sources: BTreeMap<&'a str, &'a str>,
    pub installed: &'a [external_dependencies::Installed],
    pub lock_digest: &'a str,
    pub inputs: BTreeMap<String, String>,
}

/// Run a read-only operation with the verified manifest and raw SHA-256
/// digests of the exact declared files, policy pins and lock. The Project
/// owns all handles until the final recheck. Publish only after success.
pub fn with_locked_package_inputs<T>(
    manifest: &Path,
    operation: impl Fn(&ProjectManifest, &BTreeMap<String, String>) -> T,
) -> Result<T, Vec<Diagnostic>> {
    with_locked(manifest, |view| Ok(operation(view.manifest, &view.inputs)))
}

pub(super) fn input_digests<R>(
    snapshot: &super::ProjectSnapshot<R>,
    lock: &HeldFile,
) -> Result<BTreeMap<String, String>, Vec<Diagnostic>> {
    let mut inputs = BTreeMap::new();
    let files = std::iter::once(&snapshot.held_manifest)
        .chain(&snapshot.held_sources)
        .chain(&snapshot.held_dependency_sources)
        .chain(&snapshot.held_test_dependency_sources);
    let mismatch = || {
        vec![Diagnostic::io(
            "SPX-J102",
            "package input identity mismatch",
        )]
    };
    for (declared, file) in snapshot.declared_inputs.iter().zip(files) {
        if declared.identity != file.identity {
            return Err(mismatch());
        }
        let relative = declared
            .canonical_path
            .strip_prefix(&snapshot.root)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(mismatch)?
            .replace(std::path::MAIN_SEPARATOR, "/");
        inputs.insert(relative, file.input_digest());
    }
    if inputs.len() != snapshot.declared_inputs.len()
        || inputs
            .insert(PROJECT_LOCK_FILE.to_owned(), lock.input_digest())
            .is_some()
    {
        return Err(mismatch());
    }
    Ok(inputs)
}

fn with_locked<T>(
    manifest: &Path,
    operation: impl Fn(View<'_>) -> Result<T, Vec<Diagnostic>>,
) -> Result<T, Vec<Diagnostic>> {
    with_authenticated_project(manifest, |snapshot| {
        snapshot.check()?;
        let mut lock = HeldFile::open(
            snapshot.root().join(PROJECT_LOCK_FILE),
            MAX_PROJECT_LOCK_BYTES,
        )?;
        let verified = verify_project_lock(snapshot, &lock.utf8()?)?;
        snapshot.recheck()?;
        lock.recheck()?;
        let result = operation(View {
            manifest: snapshot.manifest(),
            sources: snapshot
                .sources()
                .iter()
                .map(|s| (s.path(), s.source()))
                .collect(),
            installed: &snapshot.installed,
            lock_digest: verified.digest(),
            inputs: input_digests(snapshot, &lock)?,
        });
        lock.recheck()?;
        result
    })
    .or_else(|errors| {
        if ProjectProgram::may_follow(&errors) {
            program_link::evidence::with_locked_packages(manifest, operation)
        } else {
            Err(errors)
        }
    })
}

fn report(view: View<'_>, provider: Option<&str>) -> Result<Value, Vec<Diagnostic>> {
    let View {
        manifest,
        sources,
        installed,
        lock_digest,
        ..
    } = view;
    let missing = || {
        vec![Diagnostic::io(
            "SPX-J102",
            "package inspection source inventory changed",
        )]
    };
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
            exports = Some(declarations::surface(source)?);
        }
        let interface = declarations::interface(source)?;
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
            "interface":interface,
            "capabilities":subject.capabilities,"aliases":aliases.remove(name).unwrap_or_default()
        }));
    }
    if provider.is_some() && exports.is_none() {
        return Err(vec![Diagnostic::io(
            "SPX-J126",
            "provider is not an installed external package in this lock",
        )]);
    }
    let (exports, private) = exports.map_or_else(Default::default, |surface| {
        (surface.exports, surface.private)
    });
    Ok(
        json!({"schema":"semaprax.package-inspect.v1","lock_digest":lock_digest,
        "project":manifest.name(),"packages":packages,"provider":provider,
        "exports":exports,"private":private}),
    )
}
