//! Read-only consumer checks. Only the private scratch copy gets the candidate.
//! The real projects, their manifests, exact lock files and subjects stay put.
mod interface;
mod sites;

use super::super::project_lock::{self, ProjectLockCliError};
use super::source_catalog::digest;
use super::source_install::errors;
use super::source_stage::{read_input, Stage};
use super::update::{read_bound, write};
use semaprax::package_lock_v3::{
    verify_dependency_subject, VerifiedDependencySubject, MAX_SUBJECT_BYTES,
};
use semaprax::project::{
    self, ProjectManifest, MAX_MANIFEST_BYTES, MAX_TOTAL_SOURCE_BYTES, PROJECT_LOCK_FILE,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

type Inputs = BTreeMap<String, String>;
const MAX_REPORT: usize = 1 << 20;
const USAGE: &str = "expected package impact BASE.json CANDIDATE.json --scratch DIR CONSUMER_DIR [CONSUMER_DIR ...]";

struct Provider {
    path: PathBuf,
    bytes: Vec<u8>,
    subject: VerifiedDependencySubject,
}

fn read_subject(path: &Path) -> Result<Vec<u8>, String> {
    let dir = path.parent().ok_or(USAGE)?;
    let name = path.file_name().and_then(|s| s.to_str()).ok_or(USAGE)?;
    read_input(dir, name, MAX_SUBJECT_BYTES)
}

impl Provider {
    fn open(path: &str) -> Result<Self, String> {
        let path = std::path::absolute(path).map_err(|_| USAGE)?;
        let bytes = read_subject(&path)?;
        let subject = verify_dependency_subject(
            std::str::from_utf8(&bytes).map_err(|_| "invalid subject encoding")?,
        )
        .map_err(|_| "package subject replay failed")?;
        Ok(Self {
            path,
            bytes,
            subject,
        })
    }

    fn recheck(&self) -> Result<(), String> {
        if read_subject(&self.path)? != self.bytes {
            return Err("provider bytes changed during impact analysis".into());
        }
        Ok(())
    }
}

struct Review<'a> {
    base: &'a Provider,
    candidate: &'a Provider,
    scratch: PathBuf,
    module: String,
    generics: BTreeSet<String>,
}

fn bounded(value: &Value) -> Result<(), String> {
    if value.to_string().len() > MAX_REPORT {
        return Err("package impact exceeds 1 MiB".into());
    }
    Ok(())
}

pub(super) fn run(args: &[String]) -> Result<Value, String> {
    let [base, candidate, flag, scratch, consumers @ ..] = args else {
        return Err(USAGE.into());
    };
    if flag != "--scratch"
        || !(1..=8).contains(&consumers.len())
        || args
            .iter()
            .enumerate()
            .any(|(i, a)| i != 2 && (a.is_empty() || a.starts_with('-')))
    {
        return Err(USAGE.into());
    }
    let base = Provider::open(base)?;
    let candidate = Provider::open(candidate)?;
    let interface = interface::compare(&base.subject, &candidate.subject)?;
    bounded(&interface)?;
    let provider = &base.subject.coordinate.package;
    let parsed = semaprax::parse(&base.subject.canonical_source, "provider.spx")
        .map_err(|_| "cannot inspect verified provider")?;
    let review = Review {
        base: &base,
        candidate: &candidate,
        scratch: std::path::absolute(scratch).map_err(|_| USAGE)?,
        module: parsed.module.clone(),
        generics: parsed
            .functions
            .iter()
            .filter(|f| f.explicit_id && !f.type_parameters.is_empty())
            .map(|f| f.stable_id.clone())
            .collect(),
    };
    let mut held = BTreeMap::new();
    let mut results = Vec::new();
    for dir in consumers {
        let root = std::path::absolute(dir).map_err(|_| USAGE)?;
        let manifest = root.join("semaprax.toml");
        let (row, inputs) = project::with_locked_package_inputs(&manifest, |m, inputs| {
            review
                .consumer(&root, m, inputs)
                .map(|r| (r, inputs.clone()))
        })
        .map_err(errors)??;
        if held.insert(root, inputs).is_some() {
            return Err("duplicate consumer".into());
        }
        bounded(&row)?;
        results.push(row);
    }
    let report = json!({"schema":"semaprax.package-impact.v1","provider":provider,
        "base_sha256":digest(&base.bytes),"candidate_sha256":digest(&candidate.bytes),
        "interface":interface,"consumers":results,"execution":false,"update_authority":false});
    bounded(&report)?;
    // Recheck even the first consumer after the last candidate was analyzed.
    for (root, inputs) in held {
        for (path, expected) in inputs {
            let maximum = match path.as_str() {
                PROJECT_LOCK_FILE => project::MAX_PROJECT_LOCK_BYTES,
                "semaprax.toml" => MAX_MANIFEST_BYTES,
                _ => MAX_SUBJECT_BYTES.max(MAX_TOTAL_SOURCE_BYTES),
            };
            if digest(&read_input(&root, &path, maximum)?) != expected {
                return Err("consumer input changed during impact analysis".into());
            }
        }
    }
    base.recheck()?;
    candidate.recheck()?;
    Ok(report)
}

impl Review<'_> {
    fn consumer(
        &self,
        root: &Path,
        manifest: &ProjectManifest,
        inputs: &Inputs,
    ) -> Result<Value, String> {
        let provider = &self.base.subject.coordinate.package;
        let direct = manifest.dependencies().iter().any(|d| d.name() == provider);
        let mut row = json!({"project":manifest.name(),"lock_digest":inputs.get(PROJECT_LOCK_FILE).ok_or("missing lock")?,
            "direct":direct,"status":"unaffected","sites":[],"diagnostics":[],"instances":[]});
        let Some(installed) = manifest
            .dependency_sources()
            .iter()
            .find(|r| r.name() == provider)
        else {
            if direct {
                return Err("provider is not an external source subject".into());
            }
            return Ok(row);
        };
        if !manifest.law_sources().is_empty()
            || !manifest.rust_dependencies().is_empty()
            || manifest.dependency_policy().is_some()
        {
            return Err(
                "candidate checks require a source project without Rust, law or cooldown inputs"
                    .into(),
            );
        }
        if inputs.get(installed.path()) != Some(&digest(&self.base.bytes)) {
            return Err("base subject differs from the consumer lock".into());
        }
        let stage = Stage::new(&self.scratch.join("impact-unpublished"))?;
        let work = stage.path();
        let mut expected = inputs.clone();
        expected.remove(PROJECT_LOCK_FILE);
        expected.insert(installed.path().into(), digest(&self.candidate.bytes));
        let mut sources = BTreeMap::new();
        let mut remaining = MAX_TOTAL_SOURCE_BYTES;
        let text = read_bound(root, inputs, "semaprax.toml", MAX_MANIFEST_BYTES)?;
        write(work, "semaprax.toml", &text)?;
        for path in manifest.sources() {
            let bytes = read_bound(root, inputs, path, remaining)?;
            remaining -= bytes.len();
            write(work, path, &bytes)?;
            sources.insert(
                path.clone(),
                String::from_utf8(bytes).map_err(|_| "invalid source")?,
            );
        }
        for dep in manifest.dependency_sources() {
            if dep.name() == provider {
                write(work, dep.path(), &self.candidate.bytes)?;
                continue;
            }
            let bytes = read_bound(root, inputs, dep.path(), MAX_SUBJECT_BYTES)?;
            let subject = verify_dependency_subject(
                std::str::from_utf8(&bytes).map_err(|_| "invalid dependency")?,
            )
            .map_err(|_| "dependency replay failed")?;
            sources.insert(dep.path().into(), subject.canonical_source);
            write(work, dep.path(), &bytes)?;
        }
        let sites = sites::collect(&sources, &self.module)?;
        let templates: BTreeSet<_> = sites
            .iter()
            .filter_map(|s| s["id"].as_str())
            .filter(|id| self.generics.contains(*id))
            .collect();
        if templates.len() > 8 {
            return Err("impact exceeds eight generic templates per consumer".into());
        }
        let mut instances = Vec::new();
        for template in &templates {
            instances.push(instance_page(root, template)?);
        }
        row["instances"] = Value::Array(instances);
        row["sites"] = Value::Array(sites);
        let path = work.join("semaprax.toml");
        let normalize = |s: &str| s.replace(work.to_string_lossy().as_ref(), ".");
        match project_lock::run(&[path.to_str().ok_or(USAGE)?.into()]) {
            Ok(lock) => {
                row["status"] = json!("accepted");
                row["candidate_lock_digest"] = json!(digest(lock.as_bytes()));
            }
            Err(ProjectLockCliError::Domain(d)) if !d.is_empty() && d.len() <= 128 => {
                row["status"] = json!("refused");
                row["diagnostics"] = Value::Array(
                    d.iter()
                        .map(|e| {
                            json!({
                                "code":e.code,"message":normalize(&e.message),
                                "path":e.path.as_deref().map(normalize),
                                "line":e.span.map(|s|s.line),"column":e.span.map(|s|s.column)
                            })
                        })
                        .collect(),
                );
            }
            Err(_) => {
                return Err("candidate lock check failed or exceeded diagnostic bounds".into())
            }
        }
        for path in expected.keys() {
            read_bound(
                work,
                &expected,
                path,
                MAX_SUBJECT_BYTES
                    .max(MAX_TOTAL_SOURCE_BYTES)
                    .max(MAX_MANIFEST_BYTES),
            )?;
        }
        let staged = work.to_path_buf();
        #[cfg(any(target_os = "linux", target_vendor = "apple"))]
        drop(stage);
        if staged
            .try_exists()
            .map_err(|_| "cannot verify scratch cleanup")?
        {
            return Err("candidate scratch cleanup failed".into());
        }
        Ok(row)
    }
}

fn instance_page(root: &Path, template: &str) -> Result<Value, String> {
    let options = project::ImageFacetOptions::new(128, MAX_REPORT).map_err(errors)?;
    let path = root.join("semaprax.toml");
    let bytes =
        super::super::super::supply_chain::instance_page(&path, template, None, None, options)
            .map_err(errors)?;
    let page: Value = serde_json::from_str(&bytes).map_err(|_| "invalid instance evidence")?;
    if !page["next_cursor"].is_null() {
        return Err("impact exceeds 128 instances per template".into());
    }
    let instances = page["instances"]
        .as_array()
        .ok_or("missing instances")?
        .iter()
        .map(|i| json!({"instance_id":i["instance_id"],"type_arguments":i["type_arguments"]}))
        .collect::<Vec<_>>();
    Ok(json!({"template_id":template,"instances":instances}))
}
