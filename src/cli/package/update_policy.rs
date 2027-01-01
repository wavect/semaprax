//! Stage cooldown decisions for an exact, already selected dependency closure.
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use semaprax::package_registry::{
    cooldown,
    publication_index::{self, Date},
};
use semaprax::package_resolver_v2::{
    self as resolver, Requirement, ResolutionInput, ResolutionOptions,
};
use semaprax::project::ProjectManifest;
use serde_json::{json, Value};

use super::source_stage::read_input;

use super::source_install::errors;

fn date(at: u64) -> Result<Date, String> {
    let mut days = at / 86_400;
    for year in 1970..=9999u32 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let count = if leap { 366 } else { 365 };
        if days >= count {
            days -= count;
            continue;
        }
        for (month, count) in [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ]
        .into_iter()
        .enumerate()
        {
            if days >= count {
                days -= count;
                continue;
            }
            return Date::parse(&format!("{year:04}-{:02}-{:02}", month + 1, days + 1))
                .ok_or_else(|| "invalid as-of date".into());
        }
    }
    Err("as-of date outside supported range".into())
}

fn targets(manifest: &ProjectManifest) -> Vec<String> {
    manifest.target_matrix().map_or_else(
        || vec!["native64".into(), "wasm32".into()],
        <[String]>::to_vec,
    )
}

type Current<'a> = (&'a Path, &'a BTreeMap<String, String>, &'a ProjectManifest);

/// The old Project operation already replayed the pins against the exact
/// selected closure. Require the same bytes and a nondecreasing decision day.
fn old_decision((root, inputs, old): Current<'_>, now: Date) -> Result<(), String> {
    if old.dependency_sources().is_empty() {
        return Ok(());
    }
    for target in targets(old) {
        let name = cooldown::pin_file(&target);
        let raw = super::update::read_bound(root, inputs, &name, resolver::MAX_OUTPUT_BYTES)?;
        let text = std::str::from_utf8(&raw).map_err(|_| "invalid old resolution pin")?;
        let old_date = cooldown::recorded_as_of(text).ok_or("invalid old resolution date")?;
        if now < old_date {
            return Err("as-of date precedes old pin".into());
        }
    }
    Ok(())
}

/// Produce new pins only inside the caller's fresh private stage.
pub(super) fn stage(
    current: Current<'_>,
    destination: &Path,
    manifest: &ProjectManifest,
    versions: &BTreeMap<String, String>,
    subjects: &BTreeMap<(String, String), String>,
    index: Option<&Path>,
    at: u64,
) -> Result<Vec<Value>, String> {
    let Some(policy) = manifest.dependency_policy() else {
        if index.is_some() {
            return Err("publication index requires a cooldown policy".into());
        }
        return Ok(Vec::new());
    };
    let path = index.ok_or("cooldown policy requires a publication index")?;
    let parent = path.parent().ok_or("invalid index path")?;
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("invalid index path")?;
    let bytes = read_input(parent, name, publication_index::MAX_INDEX_BYTES)?;
    let index = publication_index::parse_index(
        std::str::from_utf8(&bytes).map_err(|_| "invalid publication index")?,
    )
    .map_err(|e| e.message)?;
    let now = date(at)?;
    old_decision(current, now)?;
    let selected: Vec<String> = versions
        .iter()
        .map(|(name, version)| {
            subjects
                .get(&(name.clone(), version.clone()))
                .cloned()
                .ok_or("selected subject missing".to_owned())
        })
        .collect::<Result<_, _>>()?;
    let locked: Vec<_> = versions
        .iter()
        .zip(&selected)
        .map(|((name, _), source)| {
            cooldown::LockedVersion::of(name, source).ok_or("invalid selected subject".to_owned())
        })
        .collect::<Result<_, _>>()?;
    let mut input = ResolutionInput {
        requirements: manifest
            .published_dependencies()
            .map(|d| Requirement {
                package: d.name().into(),
                range: d.range().into(),
            })
            .collect(),
        subjects: selected.clone(),
        target: String::new(),
        allowed_capabilities: manifest.capabilities().to_vec(),
    };
    let options = ResolutionOptions::default();
    let mut result = Vec::new();
    for target in targets(manifest) {
        input.target.clone_from(&target);
        let evidence = resolver::generate(&input, &options).map_err(errors)?;
        let verified = resolver::verify(&evidence, &input, &options).map_err(|e| e.message)?;
        let got: BTreeMap<_, _> = verified
            .packages
            .into_iter()
            .map(|c| (c.package, c.version))
            .collect();
        if &got != versions {
            return Err("resolution does not match selected closure".into());
        }
        let pin = cooldown::admit(policy, now, &index, &evidence, &selected).map_err(errors)?;
        cooldown::replay_pin(&pin, policy, &target, &locked)?;
        let file = cooldown::pin_file(&target);
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination.join(&file))
            .map_err(|_| "cannot stage resolution pin")?;
        output
            .write_all(pin.as_bytes())
            .map_err(|_| "cannot write resolution pin")?;
        result.push(
            json!({"path": file, "sha256": semaprax::audit_capsule::sha256_digest(pin.as_bytes())}),
        );
    }
    Ok(result)
}
