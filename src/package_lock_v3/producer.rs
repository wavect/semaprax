//! A producer keeps its imports for downstream linking. To independently
//! replay its target report, reconstruct the exact standalone projection
//! from the canonical entry and the approved, non-recursive subject inputs.

use super::model::Subject;
use super::{subject, Coordinate, DependencyRequirement, MAX_PACKAGES, REPORT_DOMAIN, WIRE};
use crate::diagnostic::Diagnostic;
use crate::digest_hex::{payload_digest, sha256_hex};
use crate::package_lock::wire::render_wrapper;
use crate::package_report_v2::{self, PackageReportV2Options};
use crate::project::{package_dependency_path, producer_projection, ProjectManifest};
use crate::semantic_workspace::SemanticWorkspaceSource;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const SUBJECT_SCHEMA_V5: &str = "semaprax.offline-semantic-package-subject.v5";
const DOMAIN: &[u8] = b"semaprax.offline-semantic-package-subject.v5\0";
const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Projection {
    pub(super) source: String,
    pub(super) pins: BTreeMap<String, String>,
    pub(super) versions: BTreeMap<String, String>,
}

pub(super) fn recognizes(bytes: &str) -> bool {
    bytes
        .strip_prefix("{\"schema\":\"")
        .is_some_and(|s| s.starts_with(SUBJECT_SCHEMA_V5))
}

fn refuse(message: impl Into<String>) -> Diagnostic {
    WIRE.authentication_error(message)
}

fn first(errors: Vec<Diagnostic>) -> Diagnostic {
    errors
        .into_iter()
        .next()
        .unwrap_or_else(|| refuse("producer did not check"))
}

fn strings(value: &Value, name: &str, len: usize) -> Result<Vec<String>, Diagnostic> {
    let list = value[name]
        .as_array()
        .filter(|v| v.len() == len)
        .ok_or_else(|| WIRE.wire_error("invalid producer input count"))?;
    list.iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| WIRE.wire_error("expected producer input bytes"))
        })
        .collect()
}

pub(super) fn replay(
    bytes: &str,
    work: &mut usize,
) -> Result<(Subject, Option<String>), Diagnostic> {
    if bytes.len() > LIMIT {
        return Err(WIRE.limit_error("producer subject exceeds 4 MiB"));
    }
    WIRE.charge(work, bytes.len())?;
    let payload = WIRE.parse_wrapper(bytes, SUBJECT_SCHEMA_V5, DOMAIN, "producer subject")?;
    let value: Value =
        serde_json::from_str(payload).map_err(|_| WIRE.wire_error("invalid producer payload"))?;
    let manifest = ProjectManifest::parse(WIRE.required_str(&value, "manifest")?).map_err(first)?;
    let sources = strings(&value, "sources", manifest.sources().len())?;
    let objects = strings(&value, "objects", manifest.dependency_sources().len())?;
    let (rendered, checked) = build(&manifest, sources, objects)?;
    if rendered != bytes {
        return Err(refuse(
            "producer subject differs from independently linked inputs",
        ));
    }
    Ok((checked, manifest.minimum_compiler().map(str::to_owned)))
}

/// Create a pure library subject from the manifest-ordered sources and
/// dependency objects. This verifies contents only. The author CLI also
/// authenticates the held Project lock and the publisher runs its tests.
pub fn create_project_subject(
    manifest: &ProjectManifest,
    sources: Vec<String>,
    objects: Vec<String>,
) -> Result<String, Diagnostic> {
    build(manifest, sources, objects).map(|(bytes, _)| bytes)
}

fn build(
    manifest: &ProjectManifest,
    sources: Vec<String>,
    objects: Vec<String>,
) -> Result<(String, Subject), Diagnostic> {
    if sources.len() != 2
        || manifest.sources().len() != sources.len()
        || objects.is_empty()
        || objects.len() >= MAX_PACKAGES
        || objects.len() != manifest.dependency_sources().len()
        || objects.len() != manifest.dependencies().len()
        || manifest.dependency_policy().is_some()
        || !manifest.test_dependency_sources().is_empty()
        || sources
            .iter()
            .chain(&objects)
            .try_fold(0usize, |n, s| n.checked_add(s.len()))
            .is_none_or(|size| size > LIMIT)
    {
        return Err(WIRE.limit_error(
            "producer needs two sources and one to three direct, pinned libraries within 4 MiB",
        ));
    }
    let coordinate = Coordinate {
        package: manifest.name().to_owned(),
        version: manifest
            .package_version()
            .ok_or_else(|| refuse("producer version missing"))?
            .to_owned(),
    };
    subject::validate_coordinate(&coordinate)?;
    let mut modules = manifest
        .sources()
        .iter()
        .zip(&sources)
        .map(|(path, source)| SemanticWorkspaceSource::new(path.clone(), source.clone()))
        .collect::<Vec<_>>();
    let mut pins = BTreeMap::new();
    let mut versions = BTreeMap::new();
    let mut dependencies = Vec::new();
    let mut inputs = Vec::new();
    for ((declared, file), bytes) in manifest
        .dependencies()
        .iter()
        .zip(manifest.dependency_sources())
        .zip(&objects)
    {
        // Refuse nested producer envelopes before any recursive parsing.
        if recognizes(bytes) {
            return Err(refuse(
                "producer inputs must be independent Subject-v3 or v4 libraries",
            ));
        }
        let leaf = super::verify_dependency_subject(bytes)?;
        let name = &leaf.coordinate.package;
        let version = &leaf.coordinate.version;
        let range = crate::package_range::parse_range(declared.range(), wire_error)?;
        if declared.name() != name
            || file.name() != name
            || !leaf.dependencies.is_empty()
            || !leaf.capabilities.is_empty()
            || !range.contains(crate::package_range::parse_version(version, wire_error)?)
            || manifest.target_matrix().map_or_else(
                || leaf.targets.values().any(|v| v != "available"),
                |targets| {
                    targets
                        .iter()
                        .any(|t| leaf.targets.get(t).is_none_or(|v| v != "available"))
                },
            )
        {
            return Err(refuse(
                "producer dependency differs from the declared range, authority or targets",
            ));
        }
        modules.push(SemanticWorkspaceSource::new(
            package_dependency_path(&leaf.subject_digest),
            leaf.canonical_source,
        ));
        pins.insert(name.clone(), leaf.subject_digest);
        versions.insert(name.clone(), version.clone());
        // Keep the author's range in the manifest. The independently checked
        // evidence is for one exact dependency version and object.
        dependencies.push(DependencyRequirement {
            package: name.clone(),
            range: declared.range().to_owned(),
        });
        inputs.push(json!({"package":name,"version":version,"sha256":format!("sha256:{}",sha256_hex(bytes.as_bytes()))}));
    }
    subject::validate_dependencies(&coordinate, &dependencies)?;
    let (source, joined) = producer_projection(manifest, &modules).map_err(first)?;
    let report =
        package_report_v2::build_from_canonical_source(&joined, &PackageReportV2Options::default())
            .map_err(first)?;
    let receipt = package_report_v2::verify_envelope(&report)?;
    if receipt.package != coordinate.package || !receipt.permits.is_empty() {
        return Err(refuse("linked report differs from the pure producer"));
    }
    let facts: Value =
        serde_json::from_str(&report).map_err(|_| refuse("producer report invalid"))?;
    let mut targets = BTreeMap::new();
    for row in facts["payload"]["targets"]
        .as_array()
        .ok_or_else(|| refuse("producer targets missing"))?
    {
        let target = WIRE.required_str(row, "target")?.to_owned();
        let status = if manifest
            .target_matrix()
            .is_some_and(|allowed| !allowed.contains(&target))
        {
            "unavailable"
        } else {
            WIRE.required_str(row, "status")?
        };
        targets.insert(target, status.to_owned());
    }
    if !targets.values().any(|status| status == "available") {
        return Err(refuse("producer has no available target"));
    }
    let report_digest = payload_digest(REPORT_DOMAIN, report.as_bytes());
    let payload = json!({
        "schema":SUBJECT_SCHEMA_V5, "package":coordinate.package, "version":coordinate.version,
        "manifest":manifest.to_canonical_toml(), "sources":sources, "objects":objects,
        "inputs":inputs, "minimum_compiler":manifest.minimum_compiler(),
        "dependencies":dependencies.iter().map(|d| json!({"package":d.package,"range":d.range})).collect::<Vec<_>>(),
        "capabilities":[], "targets":targets, "report_digest":report_digest
    }).to_string();
    let wire = render_wrapper(SUBJECT_SCHEMA_V5, DOMAIN, &payload);
    if wire.len() > LIMIT {
        return Err(WIRE.limit_error("producer subject exceeds 4 MiB"));
    }
    let subject = Subject {
        project: Some(Projection {
            source,
            pins,
            versions,
        }),
        coordinate,
        digest: payload_digest(DOMAIN, payload.as_bytes()),
        bytes: wire.len(),
        report,
        report_digest,
        revision: receipt.source_revision,
        targets,
        dependencies,
        capabilities: Vec::new(),
    };
    Ok((wire, subject))
}

fn wire_error(message: String) -> Diagnostic {
    WIRE.wire_error(message)
}
