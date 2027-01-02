//! Signed, version-specific package advisories under the installed trust root.
//! Verification is pure. A delegated publisher role speaks only for its own
//! namespace, and missing or expired metadata never becomes a clean verdict.
use super::{
    array, authenticate_profile, fields, label, parse, positive, shape, signature, stale, text,
    wire, Checkpoint, InstalledRoot, Result, Stamp, MAX_ROLES,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const SCHEMA: &str = "semaprax.package-advisory.v1";
const DOMAIN: &[u8] = b"semaprax.package-advisory.v1\0";
const CHECKPOINT_SCHEMA: &str = "semaprax.package-advisory-checkpoint.v1";
const MAX_COVERAGE: usize = 256;
const MAX_ADVISORIES: usize = 256;
const MAX_VERSIONS: usize = 64;
/// The longest admitted interval between issue and expiry, in seconds.
pub const MAX_WINDOW: u64 = 30 * 86400;
const CATEGORIES: [&str; 5] = ["security", "integrity", "ownership", "defect", "mistake"];

impl InstalledRoot {
    /// The delegated publisher roles, in byte order.
    pub fn publisher_roles(&self) -> impl Iterator<Item = &str> {
        self.roles
            .iter()
            .filter(|(_, role)| !role.namespace.is_empty())
            .map(|(name, _)| name.as_str())
    }
}

/// Rollback floor for advisory feeds. Its wire is distinct from the registry
/// checkpoint, because one role signs both kinds of metadata.
pub struct AdvisoryCheckpoint(Checkpoint);

impl AdvisoryCheckpoint {
    /// Only for an explicit first installation, never for a lost checkpoint.
    #[must_use]
    pub fn first_use(root: &InstalledRoot) -> Self {
        Self(Checkpoint::initial(root))
    }

    /// The caller authenticates storage and freshness of these bytes.
    pub fn from_trusted_bytes(bytes: &str) -> Result<Self> {
        let value = parse(bytes)?;
        fields(&value, &["schema", "checkpoint"])?;
        if value["schema"] != CHECKPOINT_SCHEMA {
            return Err(shape());
        }
        let inner = value["checkpoint"].as_str().ok_or_else(shape)?;
        Checkpoint::from_trusted_store_bytes(inner).map(Self)
    }

    #[must_use]
    pub fn canonical_bytes(&self) -> String {
        wire(&json!({"schema":CHECKPOINT_SCHEMA,"checkpoint":self.0.canonical_bytes()}))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Affected,
    Withdrawn,
    Reinstated,
}

struct Advisory {
    id: String,
    package: String,
    versions: BTreeSet<String>,
    state: State,
    replacement: Option<String>,
    superseded: bool,
}

impl Advisory {
    fn condemns(&self, package: &str, version: &str) -> bool {
        !self.superseded
            && self.state != State::Reinstated
            && self.package == package
            && self.versions.contains(version)
    }
}

struct Feed {
    namespace: String,
    fresh: bool,
    coverage: BTreeSet<(String, String)>,
    advisories: Vec<Advisory>,
}

/// What the supplied metadata says about one exact version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// `withdrawn`, `affected`, `clear` or `unknown`.
    pub status: &'static str,
    /// `fresh`, `stale` or `absent`.
    pub metadata: &'static str,
    /// Identifiers of the effective advisories, in feed order.
    pub advisories: Vec<String>,
    /// An exact version the publisher names as a safe successor.
    pub replacement: Option<String>,
}

/// Authenticated feeds and the checkpoint the caller should retain.
pub struct Advisories {
    feeds: Vec<Feed>,
    checkpoint: AdvisoryCheckpoint,
}

impl Advisories {
    #[must_use]
    pub fn checkpoint(&self) -> &AdvisoryCheckpoint {
        &self.checkpoint
    }

    /// An expired feed still condemns a version, but cannot clear one.
    #[must_use]
    pub fn judge(&self, package: &str, version: &str) -> Verdict {
        let mut verdict = Verdict {
            status: "unknown",
            metadata: "absent",
            advisories: Vec::new(),
            replacement: None,
        };
        let Some(feed) = self
            .feeds
            .iter()
            .find(|feed| package.starts_with(&feed.namespace))
        else {
            return verdict;
        };
        let covered = feed
            .coverage
            .contains(&(package.to_owned(), version.to_owned()));
        if !feed.fresh {
            verdict.metadata = "stale";
        } else if covered {
            verdict.metadata = "fresh";
            verdict.status = "clear";
        }
        for row in &feed.advisories {
            if !row.condemns(package, version) {
                continue;
            }
            if row.state == State::Withdrawn {
                verdict.status = "withdrawn";
            } else if verdict.status != "withdrawn" {
                verdict.status = "affected";
            }
            verdict.advisories.push(row.id.clone());
            if row.replacement.is_some() {
                verdict.replacement.clone_from(&row.replacement);
            }
        }
        verdict
    }
}

fn version(value: &str) -> Result<()> {
    let canonical = |part: &str| part.parse::<u32>().is_ok_and(|n| n.to_string() == part);
    if value.split('.').count() == 3 && value.split('.').all(canonical) {
        Ok(())
    } else {
        Err(shape())
    }
}

fn optional(value: &Value) -> Result<Option<String>> {
    if value.is_null() {
        Ok(None)
    } else {
        text(value).map(|s| Some(s.to_owned()))
    }
}

/// Read strings that the signer put in strict byte order.
fn ordered(value: &Value, limit: usize) -> Result<Vec<&str>> {
    let rows = array(value, limit)?
        .iter()
        .map(text)
        .collect::<Result<Vec<_>>>()?;
    if rows.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(shape());
    }
    Ok(rows)
}

fn coverage(value: &Value, namespace: &str) -> Result<BTreeSet<(String, String)>> {
    let mut result = BTreeSet::new();
    for row in ordered(value, MAX_COVERAGE)? {
        let (package, exact) = row.split_once('@').ok_or_else(shape)?;
        crate::package_registry::validate_identity(package).map_err(|_| shape())?;
        version(exact)?;
        if !package.starts_with(namespace) {
            return Err(signature());
        }
        result.insert((package.to_owned(), exact.to_owned()));
    }
    Ok(result)
}

fn advisories(value: &Value, covered: &BTreeSet<(String, String)>) -> Result<Vec<Advisory>> {
    let mut rows = Vec::<Advisory>::new();
    let mut index = BTreeMap::<String, usize>::new();
    for value in array(value, MAX_ADVISORIES)? {
        fields(
            value,
            &[
                "id",
                "package",
                "versions",
                "state",
                "category",
                "supersedes",
                "replacement",
            ],
        )?;
        let id = text(&value["id"])?.to_owned();
        label(&id)?;
        let package = text(&value["package"])?.to_owned();
        let versions: BTreeSet<String> = ordered(&value["versions"], MAX_VERSIONS)?
            .into_iter()
            .map(str::to_owned)
            .collect();
        let state = match text(&value["state"])? {
            "affected" => State::Affected,
            "withdrawn" => State::Withdrawn,
            "reinstated" => State::Reinstated,
            _ => return Err(shape()),
        };
        let replacement = optional(&value["replacement"])?;
        if versions.is_empty()
            || !CATEGORIES.contains(&text(&value["category"])?)
            || versions
                .iter()
                .any(|v| !covered.contains(&(package.clone(), v.clone())))
            || (state == State::Reinstated && replacement.is_some())
        {
            return Err(shape());
        }
        // Supersession names one earlier, still effective row of the package.
        match optional(&value["supersedes"])? {
            Some(prior) => {
                let prior = index.get(&prior).copied().ok_or_else(shape)?;
                let prior = &mut rows[prior];
                if prior.superseded
                    || prior.package != package
                    || prior.versions != versions
                    || (state == State::Reinstated && prior.state == State::Reinstated)
                {
                    return Err(shape());
                }
                prior.superseded = true;
            }
            None if state == State::Reinstated => return Err(shape()),
            None => {}
        }
        if index.insert(id.clone(), rows.len()).is_some() {
            return Err(shape());
        }
        rows.push(Advisory {
            id,
            package,
            versions,
            state,
            replacement,
            superseded: false,
        });
    }
    // A named successor must itself be reviewed and not condemned.
    for row in rows.iter().filter(|row| !row.superseded) {
        if let Some(next) = &row.replacement {
            if !covered.contains(&(row.package.clone(), next.clone()))
                || rows.iter().any(|other| other.condemns(&row.package, next))
            {
                return Err(shape());
            }
        }
    }
    Ok(rows)
}

/// Authenticate `(role, envelope)` pairs at one caller-supplied Unix time.
/// Forged, rolled back and malformed feeds are errors. Expired feeds are kept
/// as stale evidence. Omitted roles stay absent.
pub fn verify(
    root: &InstalledRoot,
    checkpoint: &AdvisoryCheckpoint,
    now: u64,
    envelopes: &[(&str, &str)],
) -> Result<Advisories> {
    let prior = &checkpoint.0;
    if root.registry != prior.registry
        || root.expires <= now
        || now < prior.observed_time
        || root.version < prior.root_version
        || (root.version == prior.root_version && root.digest != prior.root_digest)
    {
        return Err(stale());
    }
    let mut next = prior.clone();
    let mut names = BTreeSet::new();
    let mut feeds = Vec::new();
    for (name, bytes) in envelopes {
        let role = root
            .roles
            .get(*name)
            .filter(|role| !role.namespace.is_empty())
            .ok_or_else(signature)?;
        if !names.insert(*name) {
            return Err(shape());
        }
        // Time zero leaves expiry to this profile. Signatures, rollback and
        // same-version equivocation are still decided by the shared helper.
        let metadata = authenticate_profile(root, prior, name, bytes, 0, SCHEMA, DOMAIN)?;
        let expires = positive(&parse(bytes)?["signed"]["expires"])?;
        fields(&metadata.payload, &["issued", "coverage", "advisories"])?;
        let issued = positive(&metadata.payload["issued"])?;
        if issued >= expires || expires - issued > MAX_WINDOW {
            return Err(shape());
        }
        if issued > now {
            return Err(stale());
        }
        let covered = coverage(&metadata.payload["coverage"], &role.namespace)?;
        let advisories = advisories(&metadata.payload["advisories"], &covered)?;
        feeds.push(Feed {
            namespace: role.namespace.clone(),
            fresh: now < expires,
            coverage: covered,
            advisories,
        });
        next.roles.insert(
            (*name).to_owned(),
            Stamp {
                version: metadata.version,
                digest: metadata.digest,
            },
        );
    }
    if next.roles.len() > MAX_ROLES {
        return Err(shape());
    }
    next.root_version = root.version;
    next.root_digest.clone_from(&root.digest);
    next.observed_time = now;
    Ok(Advisories {
        feeds,
        checkpoint: AdvisoryCheckpoint(next),
    })
}
