//! Prepare a fresh checked consumer tree. Resolution, including target and
//! capability checks, is delegated to the compiler, never to catalog hints.
use super::advisory::Gate;
use super::source_catalog::{coordinate, digest, Pinned};
use super::source_stage::{read_input, Stage};
use semaprax::diagnostic::Diagnostic;
use semaprax::package_resolver_v2::{
    self as resolver, Requirement, ResolutionInput, ResolutionOptions,
};
use semaprax::project::{
    ProjectManifest, MAX_MANIFEST_BYTES, MAX_PROJECT_LOCK_BYTES, PROJECT_LOCK_FILE,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn errors(diagnostics: Vec<Diagnostic>) -> String {
    diagnostics.first().map_or_else(
        || "project verification failed".into(),
        |d| format!("{}: {}", d.code, d.message),
    )
}

fn manifest(root: &Path, name: &str, version: &str) -> Result<ProjectManifest, String> {
    let data = read_input(root, "semaprax.toml", MAX_MANIFEST_BYTES)?;
    let original =
        ProjectManifest::parse(std::str::from_utf8(&data).map_err(|_| "invalid project text")?)
            .map_err(errors)?;
    if original.dependency_policy().is_some()
        || !original.dependency_sources().is_empty()
        || !original.rust_dependencies().is_empty()
        || !original.law_sources().is_empty()
    {
        return Err(
            "select a clean table project without vendored, Rust, law or cooldown inputs".into(),
        );
    }
    if original.published_dependencies().any(|d| d.name() != name) {
        return Err("cannot select other external roots implicitly".into());
    }
    if original.dependencies().iter().any(|dep| dep.name() == name) {
        Ok(original)
    } else {
        let text = original
            .with_dependency(name, &format!("={version}"))
            .map_err(errors)?;
        ProjectManifest::parse(&text).map_err(errors)
    }
}

pub(super) fn selected(
    manifest: &ProjectManifest,
    subjects: &BTreeMap<(String, String), String>,
) -> Result<BTreeMap<String, String>, String> {
    let options = ResolutionOptions::default();
    let mut input = ResolutionInput {
        requirements: manifest
            .published_dependencies()
            .map(|d| Requirement {
                package: d.name().to_owned(),
                range: d.range().to_owned(),
            })
            .collect(),
        subjects: subjects.values().cloned().collect(),
        target: String::new(),
        allowed_capabilities: manifest.capabilities().to_vec(),
    };
    let default_targets = ["native64".to_owned(), "wasm32".to_owned()];
    let mut selection = None;
    for target in manifest.target_matrix().unwrap_or(&default_targets) {
        input.target.clone_from(target);
        let wire = resolver::generate(&input, &options).map_err(errors)?;
        let verified = resolver::verify(&wire, &input, &options).map_err(|e| errors(vec![e]))?;
        let packages: BTreeMap<_, _> = verified
            .packages
            .into_iter()
            .map(|c| (c.package, c.version))
            .collect();
        if selection.as_ref().is_some_and(|prior| prior != &packages) {
            return Err("targets select different package versions".into());
        }
        selection = Some(packages);
    }
    selection.ok_or_else(|| "no selected targets".into())
}

fn write_tree(
    stage: &Path,
    root: &Path,
    manifest: &ProjectManifest,
    sources: &str,
) -> Result<(), String> {
    let mut text = manifest.to_canonical_toml();
    let start = text
        .find("[dependencies]\n")
        .ok_or("missing dependencies")?;
    let end = text[start..]
        .find("\n\n[")
        .map_or(text.len(), |i| start + i + 1);
    text.insert_str(end, sources);
    ProjectManifest::parse(&text).map_err(errors)?;
    std::fs::write(stage.join("semaprax.toml"), text)
        .map_err(|_| "cannot stage consumer manifest")?;
    let mut budget = 16 * 1024 * 1024;
    for relative in manifest.sources() {
        let bytes = read_input(root, relative, budget)?;
        budget -= bytes.len();
        let path = stage.join(relative);
        std::fs::create_dir_all(path.parent().ok_or("invalid consumer path")?)
            .map_err(|_| "cannot stage consumer directories")?;
        use std::io::Write;
        std::fs::File::create_new(path)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|_| "cannot stage project source")?;
    }
    Ok(())
}

pub(super) fn install(args: &[String]) -> Result<Value, String> {
    let [project, coordinate_arg, flag, output, options @ ..] = args else {
        return Err("expected PROJECT package@X.Y.Z --out NEW_DIR and catalog options".into());
    };
    if flag != "--out" || project.starts_with('-') || project.is_empty() || output.is_empty() {
        return Err("select a project and fresh output".into());
    }
    let (options, gate) = Gate::take(options)?;
    let (name, version) = coordinate(coordinate_arg)?;
    let root = std::path::absolute(project).map_err(|_| "invalid project directory")?;
    let destination = std::path::absolute(output).map_err(|_| "invalid output directory")?;
    if destination.starts_with(&root) {
        return Err("select an output outside the original project".into());
    }
    let consumer = manifest(&root, name, version)?;
    let stage = Stage::new(&destination)?;
    let mut catalog = Pinned::open(&options)?;
    let subjects = catalog.subjects(name, version)?;
    let versions = selected(&consumer, &subjects)?;
    if versions.get(name).map(String::as_str) != Some(version) {
        return Err("exact package version was not selected".into());
    }
    // A condemned selection is refused. The resolver never looks for another.
    let advisories = gate
        .map(|gate| gate.admit(catalog.at, versions.iter(), &BTreeSet::new()))
        .transpose()?;
    let vendor = stage.path().join("vendor");
    std::fs::create_dir(&vendor).map_err(|_| "cannot stage vendor directory")?;
    let mut sources = String::from("\n[dependency-sources]\n");
    let mut installed = Vec::new();
    for (package, version) in versions {
        let data = subjects
            .get(&(package.clone(), version.clone()))
            .ok_or("selected subject missing")?;
        let hash = digest(data.as_bytes());
        // Preserve the full digest under the portable 64-byte segment bound.
        let (prefix, rest) = hash[7..].split_at(16);
        std::fs::create_dir_all(vendor.join(prefix)).map_err(|_| "cannot stage subject prefix")?;
        let file = format!("{prefix}/{rest}.json");
        sources.push_str(&format!("{package} = \"vendor/{file}\"\n"));
        std::fs::write(vendor.join(&file), data).map_err(|_| "cannot stage verified subject")?;
        installed.push(json!({"package":package,"version":version,"sha256":hash}));
    }
    write_tree(stage.path(), &root, &consumer, &sources)?;
    let lock = lock_stage(stage.path())?;
    let receipt = json!({"schema":"semaprax.source-install.v1","pin":catalog.pin,"at":catalog.at,"packages":installed,"lock":digest(&lock),"advisories":advisories});
    stage.publish()?;
    Ok(receipt)
}

pub(super) fn lock_stage(root: &Path) -> Result<Vec<u8>, String> {
    use super::super::project_lock::{self, ProjectLockCliError};
    for mode in ["--write", "--verify"] {
        project_lock::run(&[
            root.join("semaprax.toml")
                .to_str()
                .ok_or("invalid project path")?
                .to_owned(),
            mode.into(),
        ])
        .map_err(|err| match err {
            ProjectLockCliError::Domain(d) => errors(d),
            ProjectLockCliError::Usage(s) | ProjectLockCliError::Breaking(s) => s,
        })?;
    }
    let lock = read_input(root, PROJECT_LOCK_FILE, MAX_PROJECT_LOCK_BYTES)?;
    Ok(lock)
}
