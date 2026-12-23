//! The pinned resolutions that a `[dependency-policy]` requires.
//!
//! A build reads no clock and has no publication index, so it cannot judge an
//! age. It requires the decision of `semaprax resolve` instead: one pin for each
//! target, for this policy and for exactly the held subjects.

use super::HeldDependencySubject;
use crate::diagnostic::Diagnostic;
use crate::package_registry::cooldown::{self, LockedVersion};
use crate::project::authority::{DeclaredPathSelection, HeldFile};
use crate::project::{ProjectManifest, MANIFEST_FILE};
use std::path::Path;

/// One held pin, and the path selection that must stay the same.
type HeldPin = (DeclaredPathSelection, HeldFile);

/// The pin names that this manifest needs, one for each target. Only packages
/// from `[dependency-sources]` have a publication date; bundled ones do not.
pub(in crate::project) fn required(manifest: &ProjectManifest) -> Vec<(String, String)> {
    if manifest.dependency_policy().is_none() || manifest.dependency_sources().is_empty() {
        return Vec::new();
    }
    super::targets(manifest)
        .into_iter()
        .map(|target| (cooldown::pin_file(&target), target))
        .collect()
}

/// Hold and check every required pin.
pub(in crate::project) fn verify(
    root: &Path,
    manifest: &ProjectManifest,
    subjects: &[HeldDependencySubject],
) -> Result<Vec<HeldPin>, Vec<Diagnostic>> {
    let Some(policy) = manifest.dependency_policy() else {
        return Ok(Vec::new());
    };
    let required = required(manifest);
    if required.is_empty() {
        return Ok(Vec::new());
    }
    let locked = subjects
        .iter()
        .map(|subject| LockedVersion::of(&subject.declared_name, &subject.bytes))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| super::failure("a dependency subject names no version"))?;
    let mut held = Vec::with_capacity(required.len());
    let mut first = None;
    for (file, target) in required {
        let refused = |reason: String| {
            let mut refusals = vec![Diagnostic::io(
                cooldown::CODE,
                format!(
                    "`minimum-age-days = {}` needs a matching `{file}`: {reason}",
                    policy.minimum_age_days()
                ),
            )
            .with_help(format!(
                "run `semaprax resolve {MANIFEST_FILE} --target {target} --cache <dir> --index <index.json> --as-of <YYYY-MM-DD> --write`"
            ))];
            manifest.locate_dependency_policy(MANIFEST_FILE, &mut refusals);
            refusals
        };
        let path = root.join(&file);
        if !path.exists() {
            return Err(refused("it is not beside the manifest".to_owned()));
        }
        let selection = DeclaredPathSelection::open(&path, "dependency resolution pin")?;
        let mut pin = HeldFile::open(
            selection.canonical_path.clone(),
            crate::package_resolver_v2::MAX_OUTPUT_BYTES,
        )?;
        if pin.identity != selection.identity {
            return Err(crate::project::authority::authentication(format!(
                "{file} changed while opening"
            )));
        }
        let decision =
            cooldown::replay_pin(&pin.utf8()?, policy, &target, &locked).map_err(&refused)?;
        if *first.get_or_insert_with(|| decision.clone()) != decision {
            return Err(refused(
                "it has another index or as-of date than the pin of the first target".to_owned(),
            ));
        }
        held.push((selection, pin));
    }
    Ok(held)
}
