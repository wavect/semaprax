//! An explicitly pinned catalog of source subjects. No compiled artifact or
//! authority from the signed Registry-v3 host is imported by this route.
use super::command::Declaration;
use super::source_stage::{read_input, Stage};
use super::source_transport::Source;
use semaprax::package_lock_v3::verify_dependency_subject_with_minimum_compiler;
use semaprax::package_registry::mirror_transport::{
    MAX_MIRROR_ARTIFACT_BYTES, MAX_MIRROR_METADATA_BYTES, MAX_MIRROR_TOTAL_BYTES,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const SCHEMA: &str = "semaprax.source-catalog.v1";
const MAX_AGE: u64 = 7 * 86400;
const MAX_ENTRIES: usize = 64;

pub(super) fn digest(data: &[u8]) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(data))
    )
}

pub(super) fn is_pin(pin: &str) -> bool {
    pin.strip_prefix("sha256:").is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    })
}

fn name_ok(name: &str) -> bool {
    name.len() <= 128
        && !name.starts_with("std.")
        && !name.ends_with(['.', '-', '_'])
        && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.split('.').all(|segment| {
            !segment.is_empty()
                && segment.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
        })
}

pub(super) fn coordinate(value: &str) -> Result<(&str, &str), String> {
    let (name, version) = value.split_once('@').ok_or("expected package@X.Y.Z")?;
    if !name_ok(name) || !version_ok(version) {
        return Err("invalid package coordinate".into());
    }
    Ok((name, version))
}

fn version_ok(version: &str) -> bool {
    version.split('.').count() == 3
        && version
            .split('.')
            .all(|v| v.parse::<u32>().is_ok_and(|n| n.to_string() == v))
}

fn seconds(value: &str) -> Result<u64, String> {
    value
        .parse::<u64>()
        .ok()
        .filter(|n| n.to_string() == value)
        .ok_or_else(|| "expected canonical Unix seconds".into())
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Entry {
    package: String,
    version: String,
    digest: String,
    bytes: usize,
    requires: Vec<String>,
    minimum_compiler: Option<String>,
}
impl Entry {
    fn replay(bytes: &[u8]) -> Result<Self, String> {
        let raw = std::str::from_utf8(bytes).map_err(|_| "invalid package bytes")?;
        let (subject, minimum_compiler) = verify_dependency_subject_with_minimum_compiler(raw)
            .map_err(|e| format!("{}: subject verification failed", e.code))?;
        Ok(Self {
            package: subject.coordinate.package,
            version: subject.coordinate.version,
            digest: digest(bytes),
            bytes: bytes.len(),
            requires: subject
                .dependencies
                .into_iter()
                .map(|d| d.package)
                .collect(),
            minimum_compiler,
        })
    }
    fn path(&self) -> String {
        format!("{}.json", &self.digest[7..])
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: String,
    issued: u64,
    expires: u64,
    packages: Vec<Entry>,
    /// Commands an operator may install by name. Library resolution ignores them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    commands: Vec<Declaration>,
}

impl Catalog {
    fn validate(&self, now: u64) -> Result<(), String> {
        if self.schema != SCHEMA
            || self.issued >= self.expires
            || self.expires - self.issued > MAX_AGE
            || !(self.issued..self.expires).contains(&now)
        {
            return Err("untrusted schema or stale catalog window".into());
        }
        let mut names = BTreeSet::new();
        if !(1..=MAX_ENTRIES).contains(&self.packages.len())
            || self.packages.iter().any(|e| {
                !name_ok(&e.package)
                    || !version_ok(&e.version)
                    || !is_pin(&e.digest)
                    || !(1..=MAX_MIRROR_ARTIFACT_BYTES).contains(&e.bytes)
                    || e.requires.len() > MAX_ENTRIES
                    || e.requires.iter().any(|n| !name_ok(n))
                    || e.minimum_compiler
                        .as_ref()
                        .is_some_and(|s| s.len() > 256 || !s.is_ascii())
                    || !names.insert(&e.digest)
            })
            || self
                .packages
                .windows(2)
                .any(|p| (&p[0].package, &p[0].version) >= (&p[1].package, &p[1].version))
        {
            return Err("invalid or duplicate catalog entry".into());
        }
        if self.commands.len() > MAX_ENTRIES
            || self.commands.windows(2).any(|p| p[0].key() >= p[1].key())
            || self.commands.iter().any(|c| {
                !c.well_formed()
                    || !self
                        .packages
                        .iter()
                        .any(|e| e.package == c.package && e.version == c.version)
            })
        {
            return Err("invalid, duplicate or unmatched command declaration".into());
        }
        Ok(())
    }
}

fn read_named(file: &str, max: usize) -> Result<Vec<u8>, String> {
    let path = Path::new(file);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid input path")?;
    read_input(parent, name, max)
}

fn declarations(options: &[String]) -> Result<Vec<Declaration>, String> {
    if options.len() % 2 != 0 || options.len() / 2 > MAX_ENTRIES {
        return Err("expected at most 64 --command FILE pairs after the subjects".into());
    }
    let mut commands = options
        .chunks_exact(2)
        .map(|pair| {
            if pair[0] != "--command" {
                return Err("expected --command FILE after the subjects".to_owned());
            }
            serde_json::from_slice(&read_named(&pair[1], 64 * 1024)?)
                .map_err(|e| format!("invalid command declaration: {e}"))
        })
        .collect::<Result<Vec<Declaration>, String>>()?;
    commands.sort_by(|a, b| a.key().cmp(&b.key()));
    Ok(commands)
}

pub(super) fn create(args: &[String]) -> Result<Value, String> {
    let [out, dir, i, issued, e, expires, rest @ ..] = args else {
        return Err(
            "expected --out DIR --issued N --expires N SUBJECT... [--command FILE]...".into(),
        );
    };
    let split = rest
        .iter()
        .position(|a| a == "--command")
        .unwrap_or(rest.len());
    let (paths, commands) = rest.split_at(split);
    if out != "--out"
        || i != "--issued"
        || e != "--expires"
        || !(1..=MAX_ENTRIES).contains(&paths.len())
    {
        return Err("expected one to 64 subjects after the catalog options".into());
    }
    let mut index = Catalog {
        schema: SCHEMA.into(),
        issued: seconds(issued)?,
        expires: seconds(expires)?,
        packages: Vec::new(),
        commands: declarations(commands)?,
    };
    let stage = Stage::new(&std::path::absolute(dir).map_err(|_| "invalid catalog path")?)?;
    let mut budget = MAX_MIRROR_TOTAL_BYTES;
    for file in paths {
        let data = read_named(file, budget.min(MAX_MIRROR_ARTIFACT_BYTES))?;
        budget -= data.len();
        let entry = Entry::replay(&data)?;
        for declared in index
            .commands
            .iter()
            .filter(|c| c.package == entry.package && c.version == entry.version)
        {
            declared.check(std::str::from_utf8(&data).map_err(|_| "invalid subject")?)?;
        }
        std::fs::write(stage.path().join(entry.path()), data)
            .map_err(|_| "cannot stage subject")?;
        index.packages.push(entry);
    }
    index
        .packages
        .sort_by(|a, b| (&a.package, &a.version).cmp(&(&b.package, &b.version)));
    index.validate(index.issued)?;
    let wire = serde_json::to_vec(&index).map_err(|_| "cannot encode source catalog")?;
    if wire.len() > MAX_MIRROR_METADATA_BYTES {
        return Err("source catalog too large".into());
    }
    std::fs::write(stage.path().join("index.json"), &wire).map_err(|_| "cannot stage catalog")?;
    let receipt = json!({"schema":SCHEMA,"pin":digest(&wire),"count":paths.len(),"commands":index.commands.len()});
    stage.publish()?;
    Ok(receipt)
}

pub(super) struct Pinned {
    source: Source,
    index: Catalog,
    pub(super) pin: String,
    pub(super) at: u64,
}

impl Pinned {
    pub(super) fn open(args: &[String]) -> Result<Self, String> {
        let [kind, origin, p, pin, t, time, extra @ ..] = args else {
            return Err("expected an explicit catalog, --pin and --at".into());
        };
        if p != "--pin" || !is_pin(pin) || t != "--at" || origin.is_empty() {
            return Err("invalid catalog pin or options".into());
        }
        let at = seconds(time)?;
        let mut source = match (kind.as_str(), extra) {
            ("--directory", []) => Source::directory(Path::new(origin))?,
            ("--registry", [permission]) if permission == "--allow-network" => {
                Source::https(origin, None)?
            }
            ("--registry", [ca, path, permission])
                if ca == "--ca-der" && permission == "--allow-network" => {
                Source::https(origin, Some(path))?
            }
            _ => return Err(
                "select --directory DIR or explicitly authorize --registry HTTPS_ORIGIN with trailing --allow-network".into()
            ),
        };
        let raw = source.fetch("index.json", pin, MAX_MIRROR_METADATA_BYTES, true)?;
        let index: Catalog = serde_json::from_slice(&raw).map_err(|_| "invalid catalog")?;
        index.validate(at)?;
        if serde_json::to_vec(&index).map_err(|_| "invalid catalog")? != raw {
            return Err("noncanonical source catalog".into());
        }
        Ok(Self {
            source,
            index,
            pin: pin.clone(),
            at,
        })
    }
    pub(super) fn search(&self, query: &str) -> Result<Value, String> {
        if query.is_empty() || query.len() > 128 || query.starts_with('-') {
            return Err("expected a package name fragment".into());
        }
        let matches: Vec<_> = self
            .index
            .packages
            .iter()
            .filter(|e| e.package.contains(query))
            .collect();
        Ok(
            json!({"schema":"semaprax.source-search.v1","pin":self.pin,"at":self.at,"expires":self.index.expires,"packages":matches}),
        )
    }

    fn listed(&self, package: &str, version: &str, command: &str) -> Option<&Declaration> {
        self.index
            .commands
            .iter()
            .find(|c| c.key() == (package, version, command))
    }

    /// The live declaration of one exact command. This fetches nothing.
    pub(super) fn command(
        &self,
        package: &str,
        version: &str,
        command: &str,
    ) -> Result<Declaration, String> {
        match self.listed(package, version, command) {
            None => Err("package version does not declare this command".into()),
            Some(declared) if declared.revoked => {
                Err("command is revoked by the selected catalog".into())
            }
            Some(declared) => Ok(declared.clone()),
        }
    }

    /// What this catalog says about an installed command. Revocation is an
    /// error, so a caller cannot overlook it.
    pub(super) fn revocation(
        &self,
        package: &str,
        version: &str,
        command: &str,
        subject: &str,
    ) -> Result<&'static str, String> {
        if self
            .index
            .packages
            .iter()
            .any(|e| e.package == package && e.version == version && e.digest != subject)
        {
            return Err("catalog holds different bytes for the installed package".into());
        }
        match self.listed(package, version, command) {
            None => Ok("unlisted"),
            Some(declared) if declared.revoked => {
                Err("installed command is revoked by the selected catalog".into())
            }
            Some(_) => Ok("listed"),
        }
    }

    /// The verified subject of a command package, and of no other package.
    pub(super) fn command_subject(
        &mut self,
        package: &str,
        version: &str,
    ) -> Result<String, String> {
        let entry = self
            .index
            .packages
            .iter()
            .find(|e| e.package == package && e.version == version)
            .ok_or("requested package version is absent")?;
        let data = self
            .source
            .fetch(&entry.path(), &entry.digest, entry.bytes, false)?;
        if Entry::replay(&data)? != *entry {
            return Err("catalog metadata differs from verified subject".into());
        }
        String::from_utf8(data).map_err(|_| "invalid subject".into())
    }

    /// Traverse only dependencies recovered from verified subjects. Index hints
    /// alone can never cause a fetch. Root selection is always exact.
    pub(super) fn subjects(
        &mut self,
        root: &str,
        version: &str,
    ) -> Result<BTreeMap<(String, String), String>, String> {
        let mut pending = BTreeSet::from([root.to_owned()]);
        let mut done = BTreeSet::new();
        let mut budget = MAX_MIRROR_TOTAL_BYTES;
        let mut result = BTreeMap::new();
        while let Some(name) = pending.pop_first() {
            if !done.insert(name.clone()) {
                continue;
            }
            let mut found = false;
            for entry in self
                .index
                .packages
                .iter()
                .filter(|e| e.package == name && (name != root || e.version == version))
            {
                found = true;
                budget = budget
                    .checked_sub(entry.bytes)
                    .ok_or("source catalog download budget exhausted")?;
                let data = self
                    .source
                    .fetch(&entry.path(), &entry.digest, entry.bytes, false)?;
                if Entry::replay(&data)? != *entry {
                    return Err(
                        "catalog coordinate or dependency metadata differs from verified subject"
                            .into(),
                    );
                }
                pending.extend(entry.requires.iter().cloned());
                result.insert(
                    (name.clone(), entry.version.clone()),
                    String::from_utf8(data).map_err(|_| "invalid subject")?,
                );
            }
            if !found && name == root {
                return Err("requested package version is absent".into());
            }
        }
        Ok(result)
    }
}
