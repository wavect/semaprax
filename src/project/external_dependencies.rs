//! Exact project-local SEMAPRAX dependency closure.
//!
//! Each manifest row names one local Subject-v3, v4 or v5 envelope. We independently
//! replay every embedded Report-v2 source, resolve the complete finite set for
//! every declared target, require every supplied coordinate to be selected,
//! and then lend only the authenticated source bytes to the ordinary workspace
//! linker. No registry, ambient cache, acquisition, or process authority is
//! available here.

pub(super) mod pin;

use crate::diagnostic::Diagnostic;
use crate::package_lock_v3::{self, VerifiedDependencySubject};
use crate::package_resolver_v2::{self, Requirement, ResolutionInput, ResolutionOptions};
use crate::semantic_workspace::SemanticWorkspaceSource;

use super::{PackageDependency, ProjectManifest, PACKAGE_TARGET_NATIVE64, PACKAGE_TARGET_WASM32};

#[derive(Clone)]
pub(super) struct HeldDependencySubject {
    pub(super) declared_name: String,
    pub(super) bytes: String,
}

/// Resolution facts confined to the invocation that holds the corresponding
/// file. The report and source are not retained a second time.
pub(super) struct Installed {
    pub coordinate: package_lock_v3::Coordinate,
    pub subject_digest: String,
    pub dependencies: Vec<package_lock_v3::DependencyRequirement>,
    pub capabilities: Vec<String>,
    pub targets: std::collections::BTreeMap<String, String>,
}

pub(super) fn resolve(
    manifest: &ProjectManifest,
    inputs: Vec<HeldDependencySubject>,
) -> Result<(Vec<SemanticWorkspaceSource>, Vec<Installed>), Vec<Diagnostic>> {
    if manifest.dependency_sources().is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    if !manifest.project_profile().admits_dependency_sources() {
        return Err(failure(
            "ordinary local SEMAPRAX dependency subjects currently require the scalar Project profile or `language-command-io.owned-data.v1`",
        ));
    }
    if inputs.len() != manifest.dependency_sources().len() {
        return Err(failure(
            "the held dependency-subject inventory differs from the manifest",
        ));
    }

    let verified = close(manifest, manifest.dependencies(), inputs)?;
    Ok(verified.into_iter().map(source).unzip())
}

/// Close the test graph over the production packages and the test packages
/// together, and return the sources that only tests may use. The production
/// closure has been resolved alone before, so a test package cannot select,
/// replace or relax one of its versions: a disagreement fails here.
pub(super) fn resolve_tests(
    manifest: &ProjectManifest,
    inputs: Vec<HeldDependencySubject>,
) -> Result<Vec<SemanticWorkspaceSource>, Vec<Diagnostic>> {
    let test_sources = manifest.test_dependency_sources();
    if test_sources.is_empty() {
        return Ok(Vec::new());
    }
    let in_tests = |errors: Vec<Diagnostic>| {
        errors
            .into_iter()
            .map(|mut error| {
                error.message = format!("test dependency closure: {}", error.message).into();
                error
            })
            .collect::<Vec<_>>()
    };
    if inputs.len() != manifest.dependency_sources().len() + test_sources.len() {
        return Err(in_tests(failure(
            "the held dependency-subject inventory differs from the manifest",
        )));
    }
    let roots = [manifest.dependencies(), manifest.test_dependencies()].concat();
    let verified = close(manifest, &roots, inputs).map_err(in_tests)?;
    Ok(verified
        .into_iter()
        .filter(|subject| {
            test_sources
                .iter()
                .any(|row| row.name() == subject.coordinate.package)
        })
        .map(|subject| SemanticWorkspaceSource {
            path: test_dependency_path(&subject.subject_digest),
            source: subject.canonical_source,
        })
        .collect())
}

/// Replay `inputs` and require that `requirements` select exactly all of them.
fn close(
    manifest: &ProjectManifest,
    requirements: &[PackageDependency],
    inputs: Vec<HeldDependencySubject>,
) -> Result<Vec<VerifiedDependencySubject>, Vec<Diagnostic>> {
    let mut verified = Vec::with_capacity(inputs.len());
    let mut subject_bytes = Vec::with_capacity(inputs.len());
    for input in inputs {
        let subject = package_lock_v3::verify_dependency_subject(&input.bytes)
            .map_err(|_| failure("a local SEMAPRAX dependency subject failed exact replay"))?;
        if subject.coordinate.package != input.declared_name {
            return Err(failure(format!(
                "dependency source `{}` contains package `{}`",
                input.declared_name, subject.coordinate.package
            )));
        }
        if super::standard_dependencies::is_bundled(&subject.coordinate.package) {
            return Err(failure(format!(
                "dependency source `{}` attempts to replace a compiler-bundled standard-library package",
                subject.coordinate.package
            )));
        }
        // The outer capability list is independently supplied metadata. Bind
        // it to the authenticated source before consulting project grants, so
        // a subject cannot hide a permit from either dependency closure.
        let parsed = crate::parse(
            &subject.canonical_source,
            std::path::Path::new("dependency.spx"),
        )
        .map_err(|error| vec![error])?;
        if let Some(capability) = parsed
            .permits
            .iter()
            .find(|capability| !subject.capabilities.contains(capability))
        {
            return Err(failure(format!(
                "dependency `{}` source permits capability `{capability}` absent from its subject",
                subject.coordinate.package
            )));
        }
        if let Some(capability) = subject
            .capabilities
            .iter()
            .find(|capability| !manifest.capabilities().contains(capability))
        {
            return Err(failure(format!(
                "dependency `{}` requires capability `{capability}`, which the project does not grant",
                subject.coordinate.package
            )));
        }
        verified.push(subject);
        subject_bytes.push(input.bytes);
    }

    let mut roots = requirements
        .iter()
        .filter(|dependency| !super::standard_dependencies::is_bundled(dependency.name()))
        .map(|dependency| Requirement {
            package: dependency.name().to_owned(),
            range: dependency.range().to_owned(),
        })
        .collect::<Vec<_>>();
    // One table is sorted already; the rows of two tables are not.
    roots.sort_by(|left, right| left.package.cmp(&right.package));
    if roots.is_empty() {
        return Err(failure(
            "`[dependency-sources]` requires at least one ordinary `[dependencies]` root",
        ));
    }
    for root in &roots {
        if !verified
            .iter()
            .any(|subject| subject.coordinate.package == root.package)
        {
            return Err(failure(format!(
                "ordinary dependency `{}` has no exact `[dependency-sources]` subject",
                root.package
            )));
        }
    }

    let expected = verified
        .iter()
        .map(|subject| subject.coordinate.clone())
        .collect::<Vec<_>>();
    for target in targets(manifest) {
        let input = ResolutionInput {
            requirements: roots.clone(),
            subjects: subject_bytes.clone(),
            target: target.clone(),
            allowed_capabilities: manifest.capabilities().to_vec(),
        };
        let options = ResolutionOptions::default();
        let evidence = package_resolver_v2::generate(&input, &options).map_err(|errors| {
            if errors.iter().any(|error| error.code == "SPX-J147") {
                return errors;
            }
            failure(format!(
                "SEMAPRAX dependencies do not resolve for `{target}`"
            ))
        })?;
        let mut selected = package_resolver_v2::verify(&evidence, &input, &options)
            .map_err(|_| failure(format!("SEMAPRAX dependency replay failed for `{target}`")))?
            .packages;
        let mut expected = expected.clone();
        selected.sort();
        expected.sort();
        if selected != expected {
            return Err(failure(format!(
                "`[dependency-sources]` must contain exactly the selected closure for `{target}`"
            )));
        }
    }

    verified.sort_by(|left, right| left.coordinate.cmp(&right.coordinate));
    Ok(verified)
}

/// The declared targets, or both when the manifest has no `[targets]`.
pub(super) fn targets(manifest: &ProjectManifest) -> Vec<String> {
    manifest.target_matrix().map_or_else(
        || {
            vec![
                PACKAGE_TARGET_NATIVE64.to_owned(),
                PACKAGE_TARGET_WASM32.to_owned(),
            ]
        },
        <[String]>::to_vec,
    )
}

fn source(subject: VerifiedDependencySubject) -> (SemanticWorkspaceSource, Installed) {
    (
        SemanticWorkspaceSource {
            path: dependency_path(&subject.subject_digest),
            source: subject.canonical_source,
        },
        Installed {
            coordinate: subject.coordinate,
            subject_digest: subject.subject_digest,
            dependencies: subject.dependencies,
            targets: subject.targets,
            capabilities: subject.capabilities,
        },
    )
}

pub(crate) fn dependency_path(subject_digest: &str) -> String {
    let digest = subject_digest
        .strip_prefix("sha256:")
        .unwrap_or(subject_digest);
    format!("dependencies/{}/{}.spx", &digest[..32], &digest[32..])
}

/// Test packages keep the `dependencies/` prefix, which the linker gives its
/// package rules, below a directory that no production package can have.
fn test_dependency_path(subject_digest: &str) -> String {
    dependency_path(subject_digest).replacen(
        "dependencies/",
        super::test_dependencies::SOURCE_PREFIX,
        1,
    )
}

fn failure(message: impl Into<String>) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-J123", message.into()).with_help(
        "regenerate exact Subject-v3 files with `semaprax package-report-v2` and the package lock APIs, list the complete selected closure under `[dependency-sources]`, and keep every required target available",
    )]
}
