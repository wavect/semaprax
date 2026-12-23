//! Dependency Cooldown v1: refuse a resolution that selects a version younger
//! than the manifest allows, and record why the others were accepted.
//!
//! The age is counted in whole days from the publication date of a
//! [`PublicationIndex`] to a day that the caller names. The result wraps the
//! resolver evidence with the policy, that day and the index digest, so the
//! same inputs give the same bytes at any later time.

use super::publication_index::{Date, PublicationIndex};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::project::DependencyPolicy;
use serde_json::Value;

pub const SCHEMA: &str = "semaprax.dependency-cooldown-resolution.v1";
const DIGEST_DOMAIN: &[u8] = b"semaprax.dependency-cooldown-resolution.v1\0";
pub const CODE: &str = "SPX-J129";

fn refused(message: String, help: &str) -> Diagnostic {
    Diagnostic::io(CODE, message).with_help(help)
}

/// Apply `policy` to the selection of `evidence`, the output of Resolver v2 for
/// exactly `subjects`. Every refused version is reported.
pub fn admit(
    policy: &DependencyPolicy,
    as_of: Date,
    index: &PublicationIndex,
    evidence: &str,
    subjects: &[String],
) -> Result<String, Vec<Diagnostic>> {
    let malformed = || {
        vec![refused(
            "the resolver evidence names no selected subject".into(),
            "run `semaprax resolve` again; report this if it persists",
        )]
    };
    let parsed: Value = serde_json::from_str(evidence).map_err(|_| malformed())?;
    let selected = parsed["payload"]["selected"]
        .as_array()
        .ok_or_else(malformed)?;
    let digests = subjects
        .iter()
        .map(|subject| {
            let envelope: Value = serde_json::from_str(subject).ok()?;
            Some((envelope["digest"].as_str()?.to_owned(), subject))
        })
        .collect::<Option<std::collections::BTreeMap<_, _>>>()
        .ok_or_else(malformed)?;
    let mut rows = Vec::with_capacity(selected.len());
    let mut refusals = Vec::new();
    for row in selected {
        let [Some(package), Some(version), Some(subject)] =
            ["package", "version", "subject_digest"].map(|key| row[key].as_str())
        else {
            return Err(malformed());
        };
        let subject = digests.get(subject).ok_or_else(malformed)?;
        match accept(policy, as_of, index, package, version, subject) {
            Ok(row) => rows.push(row),
            Err(refusal) => refusals.push(refusal),
        }
    }
    if !refusals.is_empty() {
        return Err(refusals);
    }
    Ok(render(policy, as_of, index, &rows, evidence))
}

fn accept(
    policy: &DependencyPolicy,
    as_of: Date,
    index: &PublicationIndex,
    package: &str,
    version: &str,
    subject: &str,
) -> Result<String, Diagnostic> {
    let minimum = policy.minimum_age_days();
    let Some(row) = index.publication(package, version) else {
        return Err(refused(
            format!(
                "dependency `{package}@{version}` has no publication date in the index, and `minimum-age-days = {minimum}` needs one"
            ),
            "use an index of the registry that dates this version; `allow-young` does not replace a missing date",
        ));
    };
    let content = crate::audit_capsule::sha256_digest(subject.as_bytes());
    if row.content_digest != content {
        return Err(refused(
            format!(
                "dependency `{package}@{version}` in the cache has the content digest `{content}`, but the index dates `{}`",
                row.content_digest
            ),
            "take the subject and the index from the same registry",
        ));
    }
    let age = as_of.days_since(row.published);
    if age < 0 {
        return Err(refused(
            format!(
                "dependency `{package}@{version}` was published on {}, after the as-of date {as_of}",
                row.published
            ),
            "pass `--as-of` with the day of this resolution",
        ));
    }
    let reason = if age >= i64::from(minimum) {
        None
    } else if let Some(exception) = policy.exception(package, version) {
        Some(exception)
    } else {
        let wait = i64::from(minimum) - age;
        return Err(refused(
            format!(
                "dependency `{package}@{version}` was published on {} and is {age} day{} old on {as_of}, younger than `minimum-age-days = {minimum}`",
                row.published,
                if age == 1 { "" } else { "s" },
            ),
            &format!(
                "wait {wait} more day{}, narrow the range to an older version, or accept this version in `[dependency-policy]`: `allow-young = [\"{package}@{version}: <reason>\"]`",
                if wait == 1 { "" } else { "s" },
            ),
        ));
    };
    Ok(format!(
        "{{\"package\":{},\"version\":{},\"content_digest\":{},\"published\":\"{}\",\"age_days\":{age},\"allowed_young\":{}}}",
        quote_json(package),
        quote_json(version),
        quote_json(&content),
        row.published,
        reason.map_or_else(|| "null".to_owned(), quote_json),
    ))
}

fn policy_json(policy: &DependencyPolicy) -> String {
    let exceptions = policy
        .allow_young()
        .iter()
        .map(|item| {
            format!(
                "{{\"package\":{},\"version\":{},\"reason\":{}}}",
                quote_json(item.package()),
                quote_json(item.version()),
                quote_json(item.reason()),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"minimum_age_days\":{},\"allow_young\":[{exceptions}]}}",
        policy.minimum_age_days()
    )
}

fn render(
    policy: &DependencyPolicy,
    as_of: Date,
    index: &PublicationIndex,
    rows: &[String],
    evidence: &str,
) -> String {
    let payload = format!(
        "{{\"schema\":{},\"policy\":{},\"as_of\":\"{as_of}\",\"index_digest\":{},\"selected\":[{}],\"resolution\":{evidence}}}",
        quote_json(SCHEMA),
        policy_json(policy),
        quote_json(index.digest()),
        rows.join(","),
    );
    format!(
        "{{\"schema\":{},\"digest\":{},\"bytes\":{},\"payload\":{payload}}}",
        quote_json(SCHEMA),
        quote_json(&crate::digest_hex::budgeted_payload_digest(
            DIGEST_DOMAIN,
            payload.as_bytes()
        )),
        payload.len(),
    )
}

/// The as-of day that a pinned resolution records. The caller must still
/// compare the pin with a fresh result: this only reads the day to replay.
#[must_use]
pub fn recorded_as_of(pin: &str) -> Option<Date> {
    let pin: Value = serde_json::from_str(pin).ok()?;
    if pin["schema"].as_str()? != SCHEMA {
        return None;
    }
    Date::parse(pin["payload"]["as_of"].as_str()?)
}

/// The file name of the pinned resolution for one target.
#[must_use]
pub fn pin_file(target: &str) -> String {
    format!("semaprax.resolution-{target}.json")
}

/// One package version that a Project builds with, by its exact bytes.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct LockedVersion {
    package: String,
    version: String,
    content_digest: String,
}

impl LockedVersion {
    /// The version in the Subject-v3 `bytes`, if they name one.
    #[must_use]
    pub fn of(package: &str, bytes: &str) -> Option<Self> {
        let subject: Value = serde_json::from_str(bytes).ok()?;
        Some(Self {
            package: package.to_owned(),
            version: subject["payload"]["version"].as_str()?.to_owned(),
            content_digest: crate::audit_capsule::sha256_digest(bytes.as_bytes()),
        })
    }
}

/// What a pin was decided with. The pins of one Project must agree on it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Decision {
    index_digest: String,
    as_of: Date,
}

/// Check that `pin` is an intact decision for this policy, this target and
/// exactly these versions. It judges no age again. The error says what differs.
pub fn replay_pin(
    pin: &str,
    policy: &DependencyPolicy,
    target: &str,
    locked: &[LockedVersion],
) -> Result<Decision, String> {
    const PAYLOAD: &str = ",\"payload\":";
    let malformed = || "it is not an intact resolution with a dependency policy".to_owned();
    let envelope: Value = serde_json::from_str(pin).map_err(|_| malformed())?;
    let payload = &envelope["payload"];
    // Quotes inside a string are escaped, so this is the member itself.
    let bytes = pin
        .find(PAYLOAD)
        .and_then(|at| pin[at + PAYLOAD.len()..].strip_suffix('}'))
        .ok_or_else(malformed)?;
    let digest = crate::digest_hex::budgeted_payload_digest(DIGEST_DOMAIN, bytes.as_bytes());
    if envelope["schema"] != SCHEMA
        || payload["schema"] != SCHEMA
        || envelope["digest"] != digest
        || envelope["bytes"] != bytes.len()
    {
        return Err(malformed());
    }
    let as_of = payload["as_of"].as_str().and_then(Date::parse);
    let index_digest = payload["index_digest"]
        .as_str()
        .filter(|digest| super::validate_digest_shape(digest, "index_digest").is_ok());
    let (Some(as_of), Some(index_digest)) = (as_of, index_digest) else {
        return Err(malformed());
    };
    let expected: Value = serde_json::from_str(&policy_json(policy)).map_err(|_| malformed())?;
    if payload["policy"] != expected {
        return Err("it records another `[dependency-policy]`".to_owned());
    }
    if payload["resolution"]["payload"]["target"] != target {
        return Err("it was resolved for another target".to_owned());
    }
    let recorded = payload["selected"]
        .as_array()
        .ok_or_else(malformed)?
        .iter()
        .map(|row| {
            Some(LockedVersion {
                package: row["package"].as_str()?.to_owned(),
                version: row["version"].as_str()?.to_owned(),
                content_digest: row["content_digest"].as_str()?.to_owned(),
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(malformed)?;
    if let Some(extra) = locked.iter().find(|item| !recorded.contains(item)) {
        return Err(format!(
            "it does not record `{}@{}` with the bytes in `[dependency-sources]`",
            extra.package, extra.version
        ));
    }
    if let Some(absent) = recorded.iter().find(|item| !locked.contains(item)) {
        return Err(format!(
            "it records `{}@{}`, which `[dependency-sources]` does not have",
            absent.package, absent.version
        ));
    }
    Ok(Decision {
        index_digest: index_digest.to_owned(),
        as_of,
    })
}
