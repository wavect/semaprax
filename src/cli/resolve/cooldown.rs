//! The `[dependency-policy]` side of `resolve`: which index and day apply, and
//! where the manifest is to blame. The rule itself is
//! `semaprax::package_registry::cooldown`.

use super::{domain, read_pin, Mode, Parsed, ResolveCliError};
use semaprax::ast::Span;
use semaprax::diagnostic::Diagnostic;
use semaprax::package_registry::cooldown;
use semaprax::package_registry::publication_index::{
    parse_index, Date, PublicationIndex, MAX_INDEX_BYTES,
};
use semaprax::project::{DependencyPolicy, ProjectManifest};
use std::path::Path;

pub(super) struct Gate {
    policy: DependencyPolicy,
    index: PublicationIndex,
    as_of: Date,
}

/// The inputs of the policy, or `None` when the manifest has none. They are
/// read before the cache, so a missing one is reported at once.
pub(super) fn gate(
    parsed: &Parsed,
    manifest: &ProjectManifest,
) -> Result<Option<Gate>, ResolveCliError> {
    let Some(policy) = manifest.dependency_policy() else {
        if parsed.index.is_some() || parsed.as_of.is_some() {
            return Err(ResolveCliError::Domain(vec![Diagnostic::io(
                cooldown::CODE,
                "`--index` and `--as-of` need a `[dependency-policy]` table; this manifest declares none",
            )
            .with_help("add the table after `[dependencies]`: `[dependency-policy]` with `minimum-age-days = 7`")]));
        }
        return Ok(None);
    };
    let missing = |what: &str, help: &str| {
        located(
            vec![Diagnostic::io(
                cooldown::CODE,
                format!(
                    "`minimum-age-days = {}` needs {what}",
                    policy.minimum_age_days()
                ),
            )
            .with_help(help)],
            parsed,
            manifest,
        )
    };
    let Some(index) = &parsed.index else {
        return Err(missing(
            "a publication index",
            "pass `--index <index.json>`; `semaprax registry index` writes one from a registry document",
        ));
    };
    let as_of = match (parsed.as_of, &parsed.mode) {
        (Some(day), _) => day,
        (None, Mode::Verify) => {
            cooldown::recorded_as_of(&read_pin(&parsed.manifest, &parsed.target)?).ok_or_else(
                || {
                    missing(
                        "an as-of date, and the pinned resolution records none",
                        "resolve again with `--as-of <YYYY-MM-DD> --write`",
                    )
                },
            )?
        }
        (None, _) => {
            return Err(missing(
                "an as-of date, because no clock is read",
                "pass `--as-of <YYYY-MM-DD>`, the day of this resolution",
            ))
        }
    };
    Ok(Some(Gate {
        policy: policy.clone(),
        index: read_index(index)?,
        as_of,
    }))
}

impl Gate {
    pub(super) fn admit(
        &self,
        manifest: &ProjectManifest,
        evidence: &str,
        subjects: &[String],
        parsed: &Parsed,
    ) -> Result<String, ResolveCliError> {
        let output = cooldown::admit(&self.policy, self.as_of, &self.index, evidence, subjects)
            .map_err(|refusals| located(refusals, parsed, manifest))?;
        if output.len() > parsed.max_bytes {
            return Err(domain(format!(
                "resolution with its dependency policy exceeds `--max-bytes {}`",
                parsed.max_bytes
            )));
        }
        Ok(output)
    }
}

/// Point at the `minimum-age-days` line. A parsed manifest is canonical, so its
/// rendering has the bytes of the file.
fn located(
    mut refusals: Vec<Diagnostic>,
    parsed: &Parsed,
    manifest: &ProjectManifest,
) -> ResolveCliError {
    let text = manifest.to_canonical_toml();
    let mut start = 0;
    let mut span = None;
    for (index, line) in text.split('\n').enumerate() {
        if line.starts_with("minimum-age-days = ") {
            span = Some(Span {
                start,
                end: start + line.len(),
                line: index + 1,
                column: 1,
            });
            break;
        }
        start += line.len() + 1;
    }
    for refusal in &mut refusals {
        refusal.path = Some(parsed.manifest.display().to_string());
        refusal.span = span;
    }
    ResolveCliError::Domain(refusals)
}

fn read_index(path: &Path) -> Result<PublicationIndex, ResolveCliError> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| domain(format!("resolve cannot open the index: {error}")))?;
    if !metadata.is_file() || metadata.len() > MAX_INDEX_BYTES as u64 + 1 {
        return Err(domain(format!(
            "resolve `--index` must name a plain file of at most {MAX_INDEX_BYTES} bytes"
        )));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| domain(format!("resolve cannot read the index: {error}")))?;
    parse_index(&text).map_err(|error| ResolveCliError::Domain(vec![error]))
}
