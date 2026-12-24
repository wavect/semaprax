//! `[dependency-policy]`: how old a selected dependency version must be.

use super::{
    grammar, valid_dependency_identity, PackageDependency, ProjectManifest, TableReader, Value,
    LABEL,
};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;

pub(super) const TABLE: &str = "dependency-policy";
const MINIMUM: &str = "minimum-age-days";
const ALLOW: &str = "allow-young";
/// Ten years: a larger number is a typing error.
const MAX_AGE_DAYS: u32 = 3650;
const MAX_REASON_BYTES: usize = 200;

/// The declared policy. It decides nothing by itself: `semaprax resolve` applies
/// it with a publication index and an explicit day.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DependencyPolicy {
    minimum_age_days: u32,
    allow_young: Vec<YoungDependency>,
}

/// One version accepted although it is younger than the policy allows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YoungDependency {
    package: String,
    version: String,
    reason: String,
}

impl YoungDependency {
    pub fn package(&self) -> &str {
        &self.package
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    fn parse(text: &str) -> Result<Self, Vec<Diagnostic>> {
        let refused = |what: &str| {
            grammar(format!(
                "{LABEL} `[{TABLE}] {ALLOW}` entry `{text}` {what}; write `\"<package>@<x.y.z>: <reason>\"`"
            ))
        };
        let (coordinate, reason) = text.split_once(':').unwrap_or((text, ""));
        let (package, version) = coordinate
            .split_once('@')
            .ok_or_else(|| refused("names no version"))?;
        let exact = crate::package_range::parse_version(version, super::dependency_range_error);
        if !valid_dependency_identity(package) || exact.is_err() {
            return Err(refused("names no package with one exact version"));
        }
        let Some(reason) = reason.strip_prefix(' ').filter(|reason| {
            !reason.is_empty() && reason.trim() == *reason && !reason.contains(char::is_control)
        }) else {
            return Err(refused("gives no reason"));
        };
        if reason.len() > MAX_REASON_BYTES {
            return Err(refused(&format!(
                "has a reason of more than {MAX_REASON_BYTES} bytes"
            )));
        }
        Ok(Self {
            package: package.to_owned(),
            version: version.to_owned(),
            reason: reason.to_owned(),
        })
    }
}

impl DependencyPolicy {
    pub fn minimum_age_days(&self) -> u32 {
        self.minimum_age_days
    }

    pub fn allow_young(&self) -> &[YoungDependency] {
        &self.allow_young
    }

    /// The reason for accepting this exact version while it is young.
    pub fn exception(&self, package: &str, version: &str) -> Option<&str> {
        self.allow_young
            .iter()
            .find(|item| item.package == package && item.version == version)
            .map(YoungDependency::reason)
    }

    pub(super) fn parse(
        mut table: TableReader<'_>,
        has_dependencies: bool,
    ) -> Result<Self, Vec<Diagnostic>> {
        let days = table.text(MINIMUM)?;
        let minimum_age_days = days
            .parse::<u32>()
            .ok()
            .filter(|value| (1..=MAX_AGE_DAYS).contains(value) && value.to_string() == days)
            .ok_or_else(|| {
                grammar(format!(
                    "{LABEL} `[{TABLE}] {MINIMUM}` must be a whole number from 1 to {MAX_AGE_DAYS}, such as `{MINIMUM} = 7`"
                ))
            })?;
        let allow_young = table
            .optional_list(ALLOW)?
            .unwrap_or_default()
            .iter()
            .map(|text| YoungDependency::parse(text))
            .collect::<Result<Vec<_>, _>>()?;
        table.finish()?;
        if !allow_young
            .windows(2)
            .all(|pair| (&pair[0].package, &pair[0].version) < (&pair[1].package, &pair[1].version))
        {
            return Err(grammar(format!(
                "{LABEL} `[{TABLE}] {ALLOW}` must be byte-sorted by package and version, each once"
            )));
        }
        if !has_dependencies {
            return Err(grammar(format!(
                "{LABEL} `[{TABLE}]` requires a `[dependencies]` table"
            )));
        }
        Ok(Self {
            minimum_age_days,
            allow_young,
        })
    }

    pub(super) fn render(&self) -> String {
        let mut block = format!("[{TABLE}]\n{MINIMUM} = {}\n", self.minimum_age_days);
        if !self.allow_young.is_empty() {
            let items = self
                .allow_young
                .iter()
                .map(|item| format!("{}@{}: {}", item.package, item.version, item.reason))
                .collect::<Vec<_>>();
            block.push_str(&format!(
                "{ALLOW} = {}\n",
                super::super::render_array(&items)
            ));
        }
        block
    }
}

impl ProjectManifest {
    /// Point `refusals` at the `minimum-age-days` line of the manifest at `path`.
    /// A parsed manifest is canonical, so its rendering has the bytes of the file.
    pub fn locate_dependency_policy(&self, path: &str, refusals: &mut [Diagnostic]) {
        let text = self.to_canonical_toml();
        let mut start = 0;
        for (index, line) in text.split('\n').enumerate() {
            // A dependency row may have the same name, but its value is quoted.
            if line.starts_with(MINIMUM) && !line.contains('"') {
                let span = Span {
                    start,
                    end: start + line.len(),
                    line: index + 1,
                    column: 1,
                };
                for refusal in &mut *refusals {
                    refusal.path = Some(path.to_owned());
                    refusal.span = Some(span);
                }
                return;
            }
            start += line.len() + 1;
        }
    }

    /// The dependencies that a cache must supply under a policy. Packages that
    /// the compiler contains have no publication date.
    pub fn published_dependencies(&self) -> impl Iterator<Item = &PackageDependency> {
        self.dependencies()
            .iter()
            .filter(|row| !crate::project::standard_dependencies::is_bundled(row.name()))
    }
}

/// The two value forms that only this table has: a bare number, and strings that
/// may contain `, `, as a reason does.
pub(super) fn value(key: &str, text: &str) -> Option<Value> {
    match key {
        MINIMUM if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(Value::Text(text.to_owned()))
        }
        ALLOW => {
            let body = text.strip_prefix("[\"")?.strip_suffix("\"]")?;
            let items = body.split("\", \"").map(str::to_owned).collect::<Vec<_>>();
            items
                .iter()
                .all(|item| !item.is_empty() && !item.contains(['"', '\\']))
                .then_some(Value::List(items))
        }
        _ => None,
    }
}
