//! Prepare a reviewable update under a fresh private directory. Only a
//! matching review on an independent replay may publish that directory.
use super::advisory::Gate;
use super::source_catalog::{coordinate, digest, is_pin, Pinned};
use super::source_install::{errors, lock_stage};
use super::source_stage::{read_input, Stage};
use super::{update_policy, update_selection};
use semaprax::package_lock_v3::{verify_dependency_subject, MAX_SUBJECT_BYTES};
use semaprax::project::{with_locked_package_inputs, ProjectManifest, MAX_TOTAL_SOURCE_BYTES};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

type Inputs = BTreeMap<String, String>;
pub(super) type Subjects = BTreeMap<(String, String), String>;

pub(super) fn read_bound(
    root: &Path,
    inputs: &Inputs,
    relative: &str,
    max: usize,
) -> Result<Vec<u8>, String> {
    let expected = inputs.get(relative).ok_or("undeclared package input")?;
    let data = read_input(root, relative, max)?;
    if &digest(&data) != expected {
        return Err("locked input changed during update".into());
    }
    Ok(data)
}

pub(super) fn write(stage: &Path, relative: &str, data: &[u8]) -> Result<(), String> {
    // Paths come only from an admitted Project manifest or a fixed filename.
    let path = stage.join(relative);
    std::fs::create_dir_all(path.parent().ok_or("invalid candidate path")?)
        .map_err(|_| "cannot create candidate directory")?;
    std::fs::File::create_new(path)
        .and_then(|mut file| file.write_all(data))
        .map_err(|_| "cannot write candidate input".into())
}

fn current(root: &Path, manifest: &ProjectManifest, inputs: &Inputs) -> Result<Subjects, String> {
    let mut existing = Subjects::new();
    for row in manifest.dependency_sources() {
        let bytes = read_bound(root, inputs, row.path(), MAX_SUBJECT_BYTES)?;
        let text = String::from_utf8(bytes).map_err(|_| "invalid package bytes")?;
        let subject = verify_dependency_subject(&text).map_err(|_| "invalid locked package")?;
        existing.insert(
            (subject.coordinate.package, subject.coordinate.version),
            text,
        );
    }
    Ok(existing)
}

fn inventory(manifest: &ProjectManifest, subjects: &Subjects) -> Result<Vec<Value>, String> {
    let mut rows = Vec::new();
    for ((name, version), text) in subjects {
        let subject = verify_dependency_subject(text).map_err(|_| "invalid package in review")?;
        let dependencies: BTreeMap<_, _> = subject
            .dependencies
            .iter()
            .map(|d| (&d.package, &d.range))
            .collect();
        let range = manifest
            .published_dependencies()
            .find(|r| r.name() == name)
            .map(|r| r.range());
        rows.push(
            json!({"name":name,"version":version,"sha256":digest(text.as_bytes()),"range":range,
            "requires":dependencies,"capabilities":subject.capabilities,"targets":subject.targets}),
        );
    }
    Ok(rows)
}

struct Request<'a> {
    root: PathBuf,
    destination: PathBuf,
    name: &'a str,
    version: &'a str,
    catalog: &'a [String],
    index: Option<PathBuf>,
    gate: Option<Gate>,
}

impl Request<'_> {
    fn prepare(
        &self,
        manifest: &ProjectManifest,
        inputs: &Inputs,
    ) -> Result<(Stage, Value), String> {
        if !manifest.law_sources().is_empty() || !manifest.rust_dependencies().is_empty() {
            return Err("source updates require a project without Rust or law inputs".into());
        }
        let stage = Stage::new(&self.destination)?;
        let existing = current(&self.root, manifest, inputs)?;
        let before = inventory(manifest, &existing)?;
        let held: BTreeSet<_> = existing.keys().cloned().collect();
        let mut catalog = Pinned::open(self.catalog)?;
        let offered = catalog.subjects(self.name, self.version)?;
        let (candidate, subjects) =
            update_selection::select(manifest, existing, offered, self.name, self.version)?;
        let versions: BTreeMap<_, _> = subjects.keys().cloned().collect();
        let advisories = self
            .gate
            .as_ref()
            .map(|gate| gate.admit(catalog.at, versions.iter(), &held))
            .transpose()?;
        let text = candidate.to_canonical_toml();
        write(stage.path(), "semaprax.toml", text.as_bytes())?;
        let mut remaining = MAX_TOTAL_SOURCE_BYTES;
        for path in manifest.sources() {
            let bytes = read_bound(&self.root, inputs, path, remaining)?;
            remaining -= bytes.len();
            write(stage.path(), path, &bytes)?;
        }
        for row in candidate.dependency_sources() {
            let version = versions.get(row.name()).ok_or("missing selected version")?;
            let bytes = subjects
                .get(&(row.name().to_owned(), version.clone()))
                .ok_or("missing selected bytes")?;
            write(stage.path(), row.path(), bytes.as_bytes())?;
        }
        let pins = update_policy::stage(
            (&self.root, inputs, manifest),
            stage.path(),
            &candidate,
            &versions,
            &subjects,
            self.index.as_deref(),
            catalog.at,
        )?;
        let lock = lock_stage(stage.path())?;
        let after = inventory(&candidate, &subjects)?;
        let plan = json!({"schema":"semaprax.source-update.v1","package":self.name,"version":self.version,
            "catalog":catalog.pin,"at":catalog.at,"root":self.root,"destination":self.destination,
            "inputs":inputs,"before":before,"after":after,"manifest":digest(text.as_bytes()),
            "policy_pins":pins,"lock":digest(&lock),"advisories":advisories});
        Ok((stage, plan))
    }
}

pub(super) fn run(args: &[String]) -> Result<Value, String> {
    let [project, coordinate_arg, flag, output, options @ ..] = args else {
        return Err("expected PROJECT package@X.Y.Z --out NEW_DIR and catalog options".into());
    };
    if flag != "--out" || project.starts_with('-') || project.is_empty() || output.is_empty() {
        return Err("select a project and fresh output".into());
    }
    let (name, version) = coordinate(coordinate_arg)?;
    let root = std::path::absolute(project).map_err(|_| "invalid project directory")?;
    let destination = std::path::absolute(output).map_err(|_| "invalid output directory")?;
    if destination.starts_with(&root) || root.to_str().is_none() || destination.to_str().is_none() {
        return Err("select a destination outside the original project".into());
    }
    let (options, gate) = Gate::take(options)?;
    let (options, approval) = match options.as_slice() {
        [opts @ .., key, value] if key == "--approve" && is_pin(value) => (opts, Some(value)),
        opts => (opts, None),
    };
    let (catalog, index) = match options {
        [opts @ .., key, value] if key == "--index" && !value.is_empty() => (
            opts,
            Some(std::path::absolute(value).map_err(|_| "invalid index path")?),
        ),
        _ => (options, None),
    };
    let request = Request {
        root,
        destination,
        name,
        version,
        catalog,
        index,
        gate,
    };
    let (stage, mut plan) =
        with_locked_package_inputs(&request.root.join("semaprax.toml"), |manifest, inputs| {
            request.prepare(manifest, inputs)
        })
        .map_err(errors)??;
    let review = digest(plan.to_string().as_bytes());
    if let Some(expected) = approval {
        if expected != &review {
            return Err("update review differs, inspect a fresh plan before approving".into());
        }
        stage.publish()?;
    }
    plan["review"] = json!(review);
    plan["published"] = json!(approval.is_some());
    Ok(plan)
}
