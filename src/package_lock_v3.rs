//! Source-authenticated Offline Semantic Package Lock v3.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::diagnostic::Diagnostic;

mod diagnostics;
mod graph;
mod model;
mod producer;
mod subject;
use crate::package_lock::wire::WireProfile;
pub use producer::{create_project_subject, SUBJECT_SCHEMA_V5, SUBJECT_SCHEMA_V6};

pub const SCHEMA: &str = "semaprax.offline-semantic-package-lock.v3";
pub const SUBJECT_SCHEMA: &str = "semaprax.offline-semantic-package-subject.v3";
/// Subject-v4 binds an explicit minimum compiler to a package coordinate.
pub const SUBJECT_SCHEMA_V4: &str = "semaprax.offline-semantic-package-subject.v4";
const SUBJECT_DOMAIN_V4: &[u8] = b"semaprax.offline-semantic-package-subject.v4\0";
pub const MAX_PACKAGES: usize = 4;
pub const MAX_SUBJECT_BYTES: usize = 17 * 1024 * 1024;
pub const MAX_TOTAL_SUBJECT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DEPENDENCIES: usize = 64;
pub const MAX_EDGES: usize = 256;
pub const MAX_DEPTH: usize = 32;
pub const MAX_CAPABILITIES: usize = 256;
pub const MAX_WORK_UNITS: usize = 8 * 1024 * 1024;
pub const MAX_JSON_DEPTH: usize = 128;
pub const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_RENDER_BYTES: usize = 64 * 1024 * 1024;
const WIRE: WireProfile = WireProfile {
    max_depth: MAX_JSON_DEPTH,
    max_work: MAX_WORK_UNITS,
    wire_code: "SPX-PL602",
    authentication_code: "SPX-PL603",
    limit_code: "SPX-PL606",
};
const MIN_OUTPUT_BYTES: usize = 4_096;
const SUBJECT_DOMAIN: &[u8] = b"semaprax.offline-semantic-package-subject.v3\0";
const LOCK_DOMAIN: &[u8] = b"semaprax.offline-semantic-package-lock.v3\0";
const REPORT_DOMAIN: &[u8] = b"semaprax.offline-semantic-package-report.v2\0";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Coordinate {
    pub package: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DependencyRequirement {
    pub package: String,
    pub range: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LockOptions {
    pub max_bytes: usize,
}

impl LockOptions {
    pub fn new(max_bytes: usize) -> Result<Self, Diagnostic> {
        if !(MIN_OUTPUT_BYTES..=MAX_OUTPUT_BYTES).contains(&max_bytes) {
            return Err(diagnostics::option_error(
                "semantic lock v3 max_bytes is outside the frozen range",
            ));
        }
        Ok(Self { max_bytes })
    }
}

impl Default for LockOptions {
    fn default() -> Self {
        Self {
            max_bytes: MAX_OUTPUT_BYTES,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedLock {
    pub packages: Vec<Coordinate>,
}

/// Independently replayed subject facts needed by a Project that links an exact
/// local SEMAPRAX dependency. For Subject-v3 and v4 the canonical source comes
/// only from the authenticated embedded Report-v2 subject. For producers
/// (Subject-v5 and v6) it is the original entry, with its imports intact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedDependencySubject {
    pub coordinate: Coordinate,
    pub subject_digest: String,
    pub report_digest: String,
    /// Exact independently replayed Report-v2 envelope embedded by the subject.
    pub report: String,
    pub source_revision: String,
    pub canonical_source: String,
    pub dependencies: Vec<DependencyRequirement>,
    pub capabilities: Vec<String>,
    pub targets: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResolutionSubject {
    pub(crate) coordinate: Coordinate,
    pub(crate) subject_digest: String,
    pub(crate) subject_bytes: usize,
    pub(crate) dependencies: Vec<DependencyRequirement>,
    pub(crate) capabilities: Vec<String>,
    pub(crate) targets: BTreeMap<String, String>,
}

pub(crate) fn authenticate_subject_for_resolution(
    bytes: &str,
    work: &mut usize,
) -> Result<ResolutionSubject, Diagnostic> {
    let (result, overflowed) = crate::bounded_output::with_limit(MAX_RENDER_BYTES, || {
        let (subject, _) = subject::parse_subject_for_resolution(bytes, work)?;
        // The resolver must select the tested version, even if a newer
        // release satisfies the declared range. Lock replay also checks bytes.
        let mut dependencies = subject.dependencies;
        if let Some(producer) = subject.project {
            for requirement in &mut dependencies {
                let locked = producer
                    .versions
                    .get(&requirement.package)
                    .ok_or_else(|| WIRE.authentication_error("missing producer selection"))?;
                requirement.range = format!("={locked}");
            }
        }
        Ok(ResolutionSubject {
            coordinate: subject.coordinate,
            subject_digest: subject.digest,
            subject_bytes: subject.bytes,
            dependencies,
            capabilities: subject.capabilities,
            targets: subject.targets,
        })
    });
    if overflowed {
        return Err(WIRE.limit_error("semantic subject render budget exceeded"));
    }
    result
}

pub fn create_subject(
    coordinate: &Coordinate,
    report: &str,
    dependencies: &[DependencyRequirement],
    capabilities: &[String],
) -> Result<String, Vec<Diagnostic>> {
    create(coordinate, report, dependencies, capabilities, None)
}

/// Declare a version requirement on this exact subject. Authoring permits
/// future versions. Locking checks the requirements of selected packages.
pub fn create_subject_with_minimum_compiler(
    coordinate: &Coordinate,
    report: &str,
    dependencies: &[DependencyRequirement],
    capabilities: &[String],
    required: &str,
) -> Result<String, Vec<Diagnostic>> {
    if !crate::project::valid_semver(required) {
        return Err(vec![WIRE.wire_error(
            "minimum_compiler must be canonical SemVer within 128 bytes",
        )]);
    }
    create(
        coordinate,
        report,
        dependencies,
        capabilities,
        Some(required),
    )
}

fn create(
    coordinate: &Coordinate,
    report: &str,
    dependencies: &[DependencyRequirement],
    capabilities: &[String],
    required: Option<&str>,
) -> Result<String, Vec<Diagnostic>> {
    let (result, overflowed) = crate::bounded_output::with_limit(MAX_RENDER_BYTES, || {
        subject::create_subject(coordinate, report, dependencies, capabilities, required)
    });
    if overflowed {
        return Err(vec![
            WIRE.limit_error("semantic subject render budget exceeded")
        ]);
    }
    result
}

/// Replay one exact Subject-v3 to v6 envelope and return its source-authenticated
/// implementation facts. This grants no path, cache, registry, build, or
/// publication authority.
pub fn verify_dependency_subject(bytes: &str) -> Result<VerifiedDependencySubject, Diagnostic> {
    verify_dependency_subject_with_minimum_compiler(bytes).map(|(subject, _)| subject)
}

/// Return the verified source facts and the producer's declared minimum.
/// Subject-v3 reports None. This inspects a catalog entry without selecting it.
pub fn verify_dependency_subject_with_minimum_compiler(
    bytes: &str,
) -> Result<(VerifiedDependencySubject, Option<String>), Diagnostic> {
    #[cfg(any(test, feature = "unstable-workflow-profiling"))]
    SUBJECT_REPLAYS.with(|count| count.set(count.get() + 1));
    let (result, overflowed) = crate::bounded_output::with_limit(MAX_RENDER_BYTES, || {
        let mut work = 0usize;
        let (subject, minimum) = subject::parse_subject_for_resolution(bytes, &mut work)?;
        let source = crate::package_report_v2::verify_envelope_for_package_build(&subject.report)
            .map_err(|_| {
            WIRE.authentication_error("semantic dependency report replay failed")
        })?;
        if source.package != subject.coordinate.package
            || source.source_revision != subject.revision
        {
            return Err(diagnostics::confusion_error(
                "semantic dependency source differs from its subject coordinate",
            ));
        }
        let canonical_source = match subject.project {
            Some(project) => project.source,
            None => source.canonical_source,
        };
        Ok((
            VerifiedDependencySubject {
                coordinate: subject.coordinate,
                subject_digest: subject.digest,
                report_digest: subject.report_digest,
                report: subject.report,
                source_revision: subject.revision,
                canonical_source,
                dependencies: subject.dependencies,
                capabilities: subject.capabilities,
                targets: subject.targets,
            },
            minimum,
        ))
    });
    if overflowed {
        return Err(WIRE.limit_error("semantic dependency subject render budget exceeded"));
    }
    result
}

pub fn generate(subjects: &[String], options: &LockOptions) -> Result<String, Vec<Diagnostic>> {
    let (result, overflowed) =
        crate::bounded_output::with_limit(MAX_RENDER_BYTES, || graph::build(subjects, options));
    if overflowed {
        return Err(vec![
            WIRE.limit_error("semantic lock render budget exceeded")
        ]);
    }
    result.map_err(|error| vec![error])
}

pub fn verify(
    lock: &str,
    subjects: &[String],
    options: &LockOptions,
) -> Result<VerifiedLock, Diagnostic> {
    let (result, overflowed) = crate::bounded_output::with_limit(MAX_RENDER_BYTES, || {
        verify_inner(lock, subjects, options)
    });
    if overflowed {
        return Err(WIRE.limit_error("semantic lock render budget exceeded"));
    }
    result
}

fn verify_inner(
    lock: &str,
    subjects: &[String],
    options: &LockOptions,
) -> Result<VerifiedLock, Diagnostic> {
    validate_options(options)?;
    if lock.len() > options.max_bytes || lock.len() > MAX_OUTPUT_BYTES {
        return Err(WIRE.limit_error("semantic lock exceeds output bound"));
    }
    WIRE.parse_wrapper(lock, SCHEMA, LOCK_DOMAIN, "lock")?;
    let rebuilt = graph::build(subjects, options)?;
    if rebuilt != lock {
        return Err(diagnostics::replay_error(
            "semantic lock does not exactly replay subjects",
        ));
    }
    let value: Value =
        serde_json::from_str(lock).map_err(|_| WIRE.wire_error("replayed lock is not JSON"))?;
    let packages = value["payload"]["packages"]
        .as_array()
        .ok_or_else(|| WIRE.wire_error("packages missing"))?
        .iter()
        .map(|row| {
            Ok(Coordinate {
                package: WIRE.required_str(row, "package")?.to_owned(),
                version: WIRE.required_str(row, "version")?.to_owned(),
            })
        })
        .collect::<Result<Vec<_>, Diagnostic>>()?;
    Ok(VerifiedLock { packages })
}

fn validate_options(options: &LockOptions) -> Result<(), Diagnostic> {
    LockOptions::new(options.max_bytes).map(|_| ())
}

#[cfg(any(test, feature = "unstable-workflow-profiling"))]
thread_local! {
    /// Complete subject replays on this test thread. Resolver evidence is
    /// built and replayed separately and is not counted here.
    pub(crate) static SUBJECT_REPLAYS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
/// Number of complete dependency-subject replays on the current thread.
#[cfg(feature = "unstable-workflow-profiling")]
#[doc(hidden)]
pub fn subject_replay_count() -> usize {
    SUBJECT_REPLAYS.with(std::cell::Cell::get)
}

#[cfg(test)]
use graph::aggregate_targets;
#[cfg(test)]
use model::Subject;

#[cfg(test)]
mod tests;
