//! A producer keeps its imports for downstream linking. To independently
//! replay its target report, reconstruct the exact standalone projection
//! from the canonical entry and the approved subject inputs.
//!
//! Subject-v5 covers inputs that are all independent leaves. Subject-v6 covers
//! a closure in which at least one input is itself a producer.

mod closure;

use super::model::Subject;
use super::{
    subject, Coordinate, DependencyRequirement, MAX_PACKAGES, MAX_RENDER_BYTES, REPORT_DOMAIN, WIRE,
};
use crate::diagnostic::Diagnostic;
use crate::digest_hex::{payload_digest, sha256_hex};
use crate::package_lock::wire::render_wrapper;
use crate::package_report_v2::{self, PackageReportV2Options};
use crate::project::{package_dependency_path, producer_projection, ProjectManifest};
use crate::semantic_workspace::SemanticWorkspaceSource;
use closure::{Input, Node};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const SUBJECT_SCHEMA_V5: &str = "semaprax.offline-semantic-package-subject.v5";
/// Subject-v6 binds the complete closure of a producer over other producers.
pub const SUBJECT_SCHEMA_V6: &str = "semaprax.offline-semantic-package-subject.v6";
const DOMAIN_V5: &[u8] = b"semaprax.offline-semantic-package-subject.v5\0";
const DOMAIN_V6: &[u8] = b"semaprax.offline-semantic-package-subject.v6\0";
const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Projection {
    pub(super) source: String,
    /// Subject digests of the direct dependencies only. Each of those binds
    /// its own, so a lock checks the whole closure edge by edge.
    pub(super) pins: BTreeMap<String, String>,
    pub(super) versions: BTreeMap<String, String>,
}

/// The schema and digest domain of a producer envelope, or `None` for others.
fn envelope(bytes: &str) -> Option<(&'static str, &'static [u8])> {
    let schema = bytes.strip_prefix("{\"schema\":\"")?;
    if schema.starts_with(SUBJECT_SCHEMA_V5) {
        Some((SUBJECT_SCHEMA_V5, DOMAIN_V5))
    } else if schema.starts_with(SUBJECT_SCHEMA_V6) {
        Some((SUBJECT_SCHEMA_V6, DOMAIN_V6))
    } else {
        None
    }
}

pub(super) fn recognizes(bytes: &str) -> bool {
    envelope(bytes).is_some()
}

fn refuse(message: impl Into<String>) -> Diagnostic {
    WIRE.authentication_error(message)
}

fn mismatch() -> Diagnostic {
    refuse("producer dependency differs from the declared range, authority or targets")
}

fn sha256(bytes: &str) -> String {
    format!("sha256:{}", sha256_hex(bytes.as_bytes()))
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

/// The manifest and own sources of a producer payload or compact object.
fn authored(value: &Value) -> Result<(ProjectManifest, Vec<String>), Diagnostic> {
    let manifest = ProjectManifest::parse(WIRE.required_str(value, "manifest")?).map_err(first)?;
    let sources = strings(value, "sources", manifest.sources().len())?;
    Ok((manifest, sources))
}

pub(super) fn replay(
    bytes: &str,
    work: &mut usize,
) -> Result<(Subject, Option<String>), Diagnostic> {
    if bytes.len() > LIMIT {
        return Err(WIRE.limit_error("producer subject exceeds 4 MiB"));
    }
    let (schema, domain) =
        envelope(bytes).ok_or_else(|| WIRE.wire_error("producer subject schema invalid"))?;
    WIRE.charge(work, bytes.len())?;
    let payload = WIRE.parse_wrapper(bytes, schema, domain, "producer subject")?;
    let value: Value =
        serde_json::from_str(payload).map_err(|_| WIRE.wire_error("invalid producer payload"))?;
    let (manifest, sources) = authored(&value)?;
    let nodes = closure::nodes(&value, &manifest, schema)?;
    // Locks record used work, so Subject-v5 keeps its original charge.
    let mut separate = 0usize;
    let work = if schema == SUBJECT_SCHEMA_V5 {
        &mut separate
    } else {
        work
    };
    let (rendered, checked) = build(&manifest, &sources, nodes, false, work)?;
    if rendered != bytes {
        return Err(refuse(
            "producer subject differs from independently linked inputs",
        ));
    }
    Ok((checked, manifest.minimum_compiler().map(str::to_owned)))
}

/// Create a pure library subject from the manifest-ordered sources and
/// dependency objects. The objects are the original envelopes of the complete
/// closure. This verifies contents only. The author CLI also authenticates
/// the held Project lock and the publisher runs its tests.
pub fn create_project_subject(
    manifest: &ProjectManifest,
    sources: Vec<String>,
    objects: Vec<String>,
) -> Result<String, Diagnostic> {
    let nested = objects.iter().any(|bytes| recognizes(bytes));
    admit(manifest, &sources, objects.iter().map(String::len), nested)?;
    let create = || {
        let nodes = manifest
            .dependency_sources()
            .iter()
            .zip(objects)
            .map(|(row, bytes)| Node::from_envelope(row.name(), bytes))
            .collect::<Result<Vec<_>, _>>()?;
        build(manifest, &sources, nodes, nested, &mut 0).map(|(bytes, _)| bytes)
    };
    if !nested {
        return create();
    }
    let (result, overflowed) = crate::bounded_output::with_limit(MAX_RENDER_BYTES, create);
    if overflowed {
        return Err(WIRE.limit_error("producer subject render budget exceeded"));
    }
    result
}

/// Check the shape and the combined size before any source is parsed.
fn admit(
    manifest: &ProjectManifest,
    sources: &[String],
    inputs: impl ExactSizeIterator<Item = usize>,
    nested: bool,
) -> Result<(), Diagnostic> {
    let count = inputs.len();
    let direct = manifest.dependencies().len();
    let size = sources
        .iter()
        .map(String::len)
        .chain(inputs)
        .fold(0usize, usize::saturating_add);
    if sources.len() != 2
        || manifest.sources().len() != sources.len()
        || count == 0
        || count >= MAX_PACKAGES
        || count != manifest.dependency_sources().len()
        || direct > count
        || (!nested && direct != count)
        || manifest.dependency_policy().is_some()
        || !manifest.test_dependency_sources().is_empty()
        || size > LIMIT
    {
        return Err(WIRE.limit_error(
            "producer needs two sources and one to three pinned libraries within 4 MiB",
        ));
    }
    Ok(())
}

fn build(
    manifest: &ProjectManifest,
    sources: &[String],
    nodes: Vec<Node>,
    check_compiler: bool,
    work: &mut usize,
) -> Result<(String, Subject), Diagnostic> {
    // Envelope sizes are checked as the closure is rebuilt and again below.
    let nested = nodes.iter().any(Node::is_producer);
    admit(manifest, sources, nodes.iter().map(|_| 0), nested)?;
    let ready = closure::resolve(nodes, check_compiler, work)?;
    compose(manifest, sources, &ready)
}

/// Link one producer over inputs that were already rebuilt and render its
/// envelope. `ready` may hold packages that this producer does not use.
fn compose(
    manifest: &ProjectManifest,
    sources: &[String],
    ready: &BTreeMap<String, Input>,
) -> Result<(String, Subject), Diagnostic> {
    let inputs = manifest
        .dependency_sources()
        .iter()
        .map(|row| {
            ready
                .get(row.name())
                .ok_or_else(|| refuse("producer input is missing from the closure"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let nested = inputs.iter().any(|input| !input.is_leaf());
    admit(
        manifest,
        sources,
        inputs.iter().map(|input| input.wire.len()),
        nested,
    )?;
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
        .zip(sources)
        .map(|(path, source)| SemanticWorkspaceSource::new(path.clone(), source.clone()))
        .collect::<Vec<_>>();
    for input in &inputs {
        let available = |status: &String| status == "available";
        let supported = manifest.target_matrix().map_or_else(
            || input.targets.values().all(available),
            |targets| {
                targets
                    .iter()
                    .all(|target| input.targets.get(target).is_some_and(available))
            },
        );
        if !supported || input.coordinate.package == coordinate.package {
            return Err(mismatch());
        }
        modules.push(SemanticWorkspaceSource::new(
            package_dependency_path(&input.digest),
            input.source.clone(),
        ));
    }
    let mut pins = BTreeMap::new();
    let mut versions = BTreeMap::new();
    let mut dependencies = Vec::new();
    for declared in manifest.dependencies() {
        let input = inputs
            .iter()
            .find(|input| input.coordinate.package == declared.name())
            .ok_or_else(mismatch)?;
        let version = &input.coordinate.version;
        let range = crate::package_range::parse_range(declared.range(), wire_error)?;
        if !range.contains(crate::package_range::parse_version(version, wire_error)?) {
            return Err(mismatch());
        }
        pins.insert(declared.name().to_owned(), input.digest.clone());
        versions.insert(declared.name().to_owned(), version.clone());
        // Keep the author's range in the manifest. The independently checked
        // evidence is for one exact dependency version and object.
        dependencies.push(DependencyRequirement {
            package: declared.name().to_owned(),
            range: declared.range().to_owned(),
        });
    }
    subject::validate_dependencies(&coordinate, &dependencies)?;
    require_exact_closure(&dependencies, &inputs)?;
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
    let (schema, domain) = if nested {
        (SUBJECT_SCHEMA_V6, DOMAIN_V6)
    } else {
        (SUBJECT_SCHEMA_V5, DOMAIN_V5)
    };
    let pinned = inputs
        .iter()
        .map(|input| {
            let mut row = json!({
                "package":input.coordinate.package, "version":input.coordinate.version,
                "sha256":input.sha256
            });
            if nested {
                row["requires"] = json!(input.requires);
            }
            row
        })
        .collect::<Vec<_>>();
    // Every Subject-v5 input is a leaf, whose object is its exact envelope.
    let objects = inputs
        .iter()
        .map(|input| input.object())
        .collect::<Vec<_>>();
    let payload = json!({
        "schema":schema, "package":coordinate.package, "version":coordinate.version,
        "manifest":manifest.to_canonical_toml(), "sources":sources, "objects":objects,
        "inputs":pinned, "minimum_compiler":manifest.minimum_compiler(),
        "dependencies":dependencies.iter().map(|d| json!({"package":d.package,"range":d.range})).collect::<Vec<_>>(),
        "capabilities":[], "targets":targets, "report_digest":report_digest
    }).to_string();
    let wire = render_wrapper(schema, domain, &payload);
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
        digest: payload_digest(domain, payload.as_bytes()),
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

/// The supplied inputs must be exactly what the direct dependencies reach.
fn require_exact_closure(
    dependencies: &[DependencyRequirement],
    inputs: &[&Input],
) -> Result<(), Diagnostic> {
    let mut pending = dependencies
        .iter()
        .map(|dependency| dependency.package.as_str())
        .collect::<Vec<_>>();
    let mut reached = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if !reached.insert(name) {
            continue;
        }
        let input = inputs
            .iter()
            .find(|input| input.coordinate.package == name)
            .ok_or_else(|| {
                refuse(format!(
                    "producer input `{name}` is missing from the closure"
                ))
            })?;
        pending.extend(input.requires.iter().map(String::as_str));
    }
    if reached.len() != inputs.len() {
        return Err(refuse(
            "producer inputs include a package that no dependency requires",
        ));
    }
    Ok(())
}

fn wire_error(message: String) -> Diagnostic {
    WIRE.wire_error(message)
}
