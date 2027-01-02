//! Rebuild a producer's inputs in dependency order, each exactly once.
//!
//! An envelope supplied for a nested producer is never replayed recursively.
//! Only its manifest and own sources are read. Its inputs come from the same
//! shared closure, and the rebuilt envelope must have the pinned SHA-256.

use super::{authored, compose, envelope, refuse, sha256, LIMIT};
use crate::diagnostic::Diagnostic;
use crate::package_lock_v3::{
    verify_dependency_subject_with_minimum_compiler, Coordinate, SUBJECT_SCHEMA_V5, WIRE,
};
use crate::project::ProjectManifest;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One unverified input, named by the root manifest's dependency-source row.
pub(super) struct Node {
    name: String,
    sha256: String,
    body: Body,
}

enum Body {
    /// An envelope that must be a dependency-free Subject-v3 or v4 library.
    Leaf(String),
    Producer(Box<ProjectManifest>, Vec<String>),
}

/// One independently rebuilt input.
pub(super) struct Input {
    pub(super) coordinate: Coordinate,
    pub(super) digest: String,
    pub(super) sha256: String,
    pub(super) targets: BTreeMap<String, String>,
    /// The canonical source a consumer links, with its imports intact.
    pub(super) source: String,
    /// The exact original envelope.
    pub(super) wire: String,
    /// Direct package names in manifest order, which is sorted.
    pub(super) requires: Vec<String>,
    /// The authored inputs of a producer, or `None` for a leaf.
    authored: Option<(String, Vec<String>)>,
}

impl Input {
    pub(super) fn is_leaf(&self) -> bool {
        self.authored.is_none()
    }

    /// The Subject-v6 object. Packages shared by several producers are
    /// listed once in the root instead of inside each of them.
    pub(super) fn object(&self) -> Value {
        match &self.authored {
            None => Value::String(self.wire.clone()),
            Some((manifest, sources)) => json!({"manifest":manifest,"sources":sources}),
        }
    }
}

impl Node {
    pub(super) fn leaf(name: &str, bytes: String) -> Self {
        Self {
            name: name.to_owned(),
            sha256: sha256(&bytes),
            body: Body::Leaf(bytes),
        }
    }

    /// Read an original envelope supplied by the author's locked Project.
    pub(super) fn from_envelope(name: &str, bytes: String) -> Result<Self, Diagnostic> {
        let Some((schema, domain)) = envelope(&bytes) else {
            return Ok(Self::leaf(name, bytes));
        };
        let payload = WIRE.parse_wrapper(&bytes, schema, domain, "producer input")?;
        let value: Value = serde_json::from_str(payload)
            .map_err(|_| WIRE.wire_error("invalid producer input payload"))?;
        let (manifest, sources) = authored(&value)?;
        Ok(Self {
            name: name.to_owned(),
            sha256: sha256(&bytes),
            body: Body::Producer(Box::new(manifest), sources),
        })
    }

    /// Read one compact Subject-v6 object and its pinned envelope hash.
    pub(super) fn from_object(name: &str, object: &Value, pin: &Value) -> Result<Self, Diagnostic> {
        if WIRE.required_str(pin, "package")? != name {
            return Err(refuse("producer input order differs from its manifest"));
        }
        let body = if let Some(bytes) = object.as_str() {
            Body::Leaf(bytes.to_owned())
        } else {
            let (manifest, sources) = authored(object)?;
            Body::Producer(Box::new(manifest), sources)
        };
        Ok(Self {
            name: name.to_owned(),
            sha256: WIRE.required_str(pin, "sha256")?.to_owned(),
            body,
        })
    }

    pub(super) fn is_producer(&self) -> bool {
        matches!(self.body, Body::Producer(..))
    }

    /// Every input a producer was tested with, not just its direct ones.
    fn needs(&self) -> impl Iterator<Item = &str> {
        let rows = match &self.body {
            Body::Leaf(_) => &[][..],
            Body::Producer(manifest, _) => manifest.dependency_sources(),
        };
        rows.iter().map(|row| row.name())
    }

    fn rebuild(
        self,
        ready: &BTreeMap<String, Input>,
        check_compiler: bool,
    ) -> Result<Input, Diagnostic> {
        let input = match self.body {
            Body::Leaf(wire) => {
                // Refuse a producer envelope before any recursive parsing.
                if envelope(&wire).is_some() {
                    return Err(refuse(
                        "producer inputs must be independent Subject-v3 or v4 libraries",
                    ));
                }
                if sha256(&wire) != self.sha256 {
                    return Err(substituted(&self.name));
                }
                let (leaf, minimum) = verify_dependency_subject_with_minimum_compiler(&wire)?;
                if check_compiler {
                    require_compiler(&leaf.coordinate, minimum.as_deref())?;
                }
                if !leaf.dependencies.is_empty() || !leaf.capabilities.is_empty() {
                    return Err(super::mismatch());
                }
                Input {
                    coordinate: leaf.coordinate,
                    digest: leaf.subject_digest,
                    sha256: self.sha256,
                    targets: leaf.targets,
                    source: leaf.canonical_source,
                    wire,
                    requires: Vec::new(),
                    authored: None,
                }
            }
            Body::Producer(manifest, sources) => {
                let (wire, subject) = compose(&manifest, &sources, ready)?;
                if sha256(&wire) != self.sha256 {
                    return Err(substituted(&self.name));
                }
                if check_compiler {
                    require_compiler(&subject.coordinate, manifest.minimum_compiler())?;
                }
                let projection = subject
                    .project
                    .ok_or_else(|| refuse("producer projection missing"))?;
                Input {
                    coordinate: subject.coordinate,
                    digest: subject.digest,
                    sha256: self.sha256,
                    targets: subject.targets,
                    source: projection.source,
                    wire,
                    requires: subject
                        .dependencies
                        .into_iter()
                        .map(|dependency| dependency.package)
                        .collect(),
                    authored: Some((manifest.to_canonical_toml(), sources)),
                }
            }
        };
        if input.coordinate.package != self.name {
            return Err(super::mismatch());
        }
        Ok(input)
    }
}

fn substituted(name: &str) -> Diagnostic {
    refuse(format!(
        "producer input `{name}` differs from its pinned envelope over the shared closure"
    ))
}

fn require_compiler(coordinate: &Coordinate, minimum: Option<&str>) -> Result<(), Diagnostic> {
    minimum.map_or(Ok(()), |required| {
        let owner = format!("Dependency {}@{}", coordinate.package, coordinate.version);
        crate::project::check_minimum_compiler(required, &owner)
    })
}

/// Rebuild every node after the nodes it needs. `check_compiler` applies each
/// declared minimum to the running compiler. During replay, selection checks
/// leaf minimums and manifest parsing checks producer minimums.
pub(super) fn resolve(
    mut pending: Vec<Node>,
    check_compiler: bool,
    work: &mut usize,
) -> Result<BTreeMap<String, Input>, Diagnostic> {
    let names: BTreeSet<String> = pending.iter().map(|node| node.name.clone()).collect();
    if names.len() != pending.len() {
        return Err(refuse("producer inputs repeat a package"));
    }
    if let Some(missing) = pending
        .iter()
        .flat_map(Node::needs)
        .find(|need| !names.contains(*need))
    {
        return Err(refuse(format!(
            "producer input `{missing}` is missing from the closure"
        )));
    }
    let mut ready = BTreeMap::new();
    let mut total = 0usize;
    while !pending.is_empty() {
        let next = pending
            .iter()
            .position(|node| node.needs().all(|need| ready.contains_key(need)))
            .ok_or_else(|| refuse("producer inputs contain a cycle"))?;
        let node = pending.remove(next);
        let name = node.name.clone();
        let input = node.rebuild(&ready, check_compiler)?;
        total = total.saturating_add(input.wire.len());
        if total > LIMIT {
            return Err(WIRE.limit_error("producer input envelopes exceed 4 MiB"));
        }
        WIRE.charge(work, input.wire.len())?;
        ready.insert(name, input);
    }
    Ok(ready)
}

/// Read the objects of a parsed producer payload without checking them.
pub(super) fn nodes(
    value: &Value,
    manifest: &ProjectManifest,
    schema: &str,
) -> Result<Vec<Node>, Diagnostic> {
    let rows = manifest.dependency_sources();
    if schema == SUBJECT_SCHEMA_V5 {
        let objects = super::strings(value, "objects", rows.len())?;
        return Ok(rows
            .iter()
            .zip(objects)
            .map(|(row, bytes)| Node::leaf(row.name(), bytes))
            .collect());
    }
    let list = |name: &str| {
        value[name]
            .as_array()
            .filter(|list| list.len() == rows.len())
            .ok_or_else(|| WIRE.wire_error("invalid producer input count"))
    };
    rows.iter()
        .zip(list("objects")?)
        .zip(list("inputs")?)
        .map(|((row, object), pin)| Node::from_object(row.name(), object, pin))
        .collect()
}
