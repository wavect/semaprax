//! Read-only comparison of independently resolved Subject-v3 catalogs.
//! A stored pin is used for byte equality only. All graph facts come from
//! the resolver's fresh output, never from deserializing a supplied lock.
use super::{domain, parse, read_pin, resolve, usage, Mode, Parsed, ResolveCliError, Resolved};
use semaprax::project::{DependencyPolicy, ProjectManifest};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

const MAX_REVIEW_BYTES: usize = 256 * 1024;

pub(super) fn run(args: &[String]) -> Result<String, ResolveCliError> {
    let (baseline, candidate, strict) = inputs(args)?;
    let (before, old_policy) = {
        let resolved = resolve(&baseline)?;
        if read_pin(&baseline.manifest, &baseline.target)? != resolved.output {
            return Err(domain("baseline resolution is stale or malformed".into()));
        }
        sides(&resolved)?
    };
    // Finish the baseline before loading any candidate subjects.
    let (after, new_policy) = sides(&resolve(&candidate)?)?;
    let (mut report, mut changed) = compare(&candidate.target, &before, &after);
    // Only manifests with a policy get the key, so other reports keep their bytes.
    if old_policy != new_policy {
        report["dependency_policy"] = json!({"before": old_policy, "after": new_policy});
        report["status"] = json!("changed");
        changed = true;
    }
    let output = report.to_string();
    if output.len() + 1 > candidate.max_bytes.min(MAX_REVIEW_BYTES) {
        return Err(domain("resolution review exceeds output bound".into()));
    }
    if strict && changed {
        Err(ResolveCliError::StrictChange(output))
    } else {
        Ok(output)
    }
}

fn sides(resolved: &Resolved) -> Result<(Graph, Option<Value>), ResolveCliError> {
    Ok((project(&resolved.evidence)?, policy(&resolved.manifest)))
}

fn policy(manifest: &ProjectManifest) -> Option<Value> {
    manifest
        .dependency_policy()
        .map(|policy: &DependencyPolicy| {
            json!({
                "minimum_age_days": policy.minimum_age_days(),
                "allow_young": policy.allow_young().iter().map(|item| json!({
                    "package": item.package(), "version": item.version(), "reason": item.reason(),
                })).collect::<Vec<_>>(),
            })
        })
}

fn inputs(args: &[String]) -> Result<(Parsed, Parsed, bool), ResolveCliError> {
    let mut baseline = None;
    let mut cache = None;
    let mut index = None;
    let mut common = Vec::new();
    let mut seen = BTreeSet::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let option = arg.as_str();
        if !option.starts_with('-') {
            common.push(arg.clone());
            continue;
        }
        if !seen.insert(option) {
            return Err(usage(format!("resolve review repeats option `{option}`")));
        }
        match option {
            "--strict" => continue,
            "--write" | "--verify" => {
                return Err(usage("resolve review cannot use --write or --verify"))
            }
            "--review" | "--baseline-cache" | "--baseline-index" | "--cache" | "--target"
            | "--max-bytes" | "--index" | "--as-of" => {}
            _ => return Err(usage(format!("unknown resolve option `{option}`"))),
        }
        let value = iter
            .next()
            .filter(|s| !s.starts_with('-') && !s.is_empty())
            .ok_or_else(|| usage(format!("resolve option `{option}` requires a value")))?;
        match option {
            "--review" => baseline = Some(PathBuf::from(value)),
            "--baseline-cache" => cache = Some(PathBuf::from(value)),
            "--baseline-index" => index = Some(PathBuf::from(value)),
            _ => {
                common.push(arg.clone());
                common.push(value.clone());
            }
        }
    }
    let baseline =
        baseline.ok_or_else(|| usage("resolve review requires --review <baseline-manifest>"))?;
    let cache = cache.ok_or_else(|| usage("resolve review requires --baseline-cache <dir>"))?;
    let candidate = parse(&common)?;
    let old = Parsed {
        manifest: super::super::project::resolve_positional(baseline),
        target: candidate.target.clone(),
        cache,
        max_bytes: candidate.max_bytes,
        // Replay the pin: a policy takes the as-of day from it.
        mode: Mode::Verify,
        index,
        as_of: None,
    };
    Ok((old, candidate, seen.contains("--strict")))
}

#[derive(Deserialize)]
struct Envelope<T> {
    digest: String,
    payload: T,
}

#[derive(Deserialize)]
struct Resolution {
    catalog: Catalog,
    requirements: Vec<Requirement>,
    allowed_capabilities: Vec<String>,
    selected: Vec<Selection>,
    lock: Envelope<Lock>,
}

#[derive(Deserialize)]
struct Catalog {
    digest: String,
}

#[derive(Deserialize)]
struct Requirement {
    package: String,
    range: String,
}

#[derive(Deserialize)]
struct Selection {
    package: String,
    version: String,
    subject_digest: String,
}

#[derive(Deserialize)]
struct Lock {
    edges: Vec<Edge>,
}

#[derive(Deserialize)]
struct Edge {
    requirement: Requirement,
    dependent: Coordinate,
    selected: Coordinate,
}

#[derive(Deserialize)]
struct Coordinate {
    package: String,
    version: String,
}

type EdgeMap = BTreeMap<(String, String), Value>;

struct Graph {
    resolution: String,
    catalog: String,
    lock: String,
    roots: BTreeMap<String, String>,
    policy: Vec<String>,
    selected: BTreeMap<String, Selection>,
    edges: EdgeMap,
}

fn project(generated: &str) -> Result<Graph, ResolveCliError> {
    let envelope: Envelope<Resolution> = serde_json::from_str(generated)
        .map_err(|_| domain("cannot project resolver evidence for review".into()))?;
    let body = envelope.payload;
    let mut edges = BTreeMap::new();
    for edge in body.lock.payload.edges {
        edges.insert(
            (edge.dependent.package, edge.selected.package),
            json!({"range":edge.requirement.range,"dependent_version":edge.dependent.version,
                   "selected_version":edge.selected.version}),
        );
    }
    Ok(Graph {
        resolution: envelope.digest,
        catalog: body.catalog.digest,
        lock: body.lock.digest,
        roots: body
            .requirements
            .into_iter()
            .map(|r| (r.package, r.range))
            .collect(),
        policy: body.allowed_capabilities,
        selected: body
            .selected
            .into_iter()
            .map(|s| (s.package.clone(), s))
            .collect(),
        edges,
    })
}

impl Graph {
    fn binding(&self) -> Value {
        json!({"resolution":self.resolution, "catalog":self.catalog, "lock":self.lock})
    }

    /// The first shortest path per root, ties broken by package bytes.
    fn paths(&self, destination: &str) -> Vec<Vec<&str>> {
        let mut result = Vec::new();
        for root in self.roots.keys() {
            let mut queue = VecDeque::from([vec![root.as_str()]]);
            let mut seen = BTreeSet::from([root.as_str()]);
            while let Some(path) = queue.pop_front() {
                let current = path[path.len() - 1];
                if current == destination {
                    result.push(path);
                    break;
                }
                for (dependent, dependency) in self.edges.keys() {
                    if dependent == current && seen.insert(dependency.as_str()) {
                        let mut next = path.clone();
                        next.push(dependency.as_str());
                        queue.push_back(next);
                    }
                }
            }
        }
        result
    }
}

fn side(graph: &Graph, name: &str) -> Option<Value> {
    graph.selected.get(name).map(|selection| {
        json!({
            "version":selection.version,
            "subject":selection.subject_digest,
            "paths":graph.paths(name),
        })
    })
}

// Resolver-v2 already validated each component as a canonical decimal u32.
fn version(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split('.').map(|part| (part.len(), part))
}

fn compare(target: &str, a: &Graph, b: &Graph) -> (Value, bool) {
    let mut selections = Vec::new();
    for name in a
        .selected
        .keys()
        .chain(b.selected.keys())
        .collect::<BTreeSet<_>>()
    {
        let kind = match (a.selected.get(name), b.selected.get(name)) {
            (None, Some(_)) => "added",
            (Some(_), None) => "removed",
            (Some(x), Some(y)) if x.version != y.version => {
                if version(&x.version).lt(version(&y.version)) {
                    "upgrade"
                } else {
                    "downgrade"
                }
            }
            (Some(x), Some(y)) if x.subject_digest != y.subject_digest => "replaced",
            _ => continue,
        };
        selections.push(
            json!({"package":name, "change":kind, "before":side(a,name),"after":side(b,name)}),
        );
    }
    let mut edges = Vec::new();
    for key in a
        .edges
        .keys()
        .chain(b.edges.keys())
        .collect::<BTreeSet<_>>()
    {
        let left = a.edges.get(key);
        let right = b.edges.get(key);
        if left != right {
            edges.push(json!({"dependent":key.0, "dependency":key.1,"before":left,"after":right}));
        }
    }
    let mut roots = Vec::new();
    for name in a
        .roots
        .keys()
        .chain(b.roots.keys())
        .collect::<BTreeSet<_>>()
    {
        let left = a.roots.get(name);
        let right = b.roots.get(name);
        if left != right {
            roots.push(json!({"package":name,"before":left,"after":right}));
        }
    }
    let policy = (a.policy != b.policy).then(|| json!({"before":a.policy, "after":b.policy}));
    let changed = !roots.is_empty()
        || policy.is_some()
        || !selections.is_empty()
        || !edges.is_empty()
        || a.lock != b.lock;
    let status = if changed {
        "changed"
    } else if a.catalog != b.catalog {
        "catalog_only"
    } else {
        "unchanged"
    };
    (
        json!({
            "schema":"semaprax.resolution-review.v1",
            "target":target, "authority":"none", "status":status,
            "before":a.binding(), "after":b.binding(),
            "roots":roots, "allowed_capabilities":policy, "selections":selections, "edges":edges,
        }),
        changed,
    )
}
