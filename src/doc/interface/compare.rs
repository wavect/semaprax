//! Two checked module inputs, followed by exact identity and byte rechecks.
use super::{inventory, Inventory};
use crate::audit_capsule::sha256_digest;
use crate::patch::{
    canonical_source_path, read_source_snapshot_bounded, validate_source_unchanged_bounded,
    SourceSnapshot,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const SCHEMA: &str = "semaprax.interface-diff.v1";
const SOURCE_LIMIT: usize = 1_048_576;
struct Input {
    path: PathBuf,
    snapshot: SourceSnapshot,
    digest: String,
}

impl Input {
    fn open(path: &Path) -> Result<Self, &'static str> {
        let path = canonical_source_path(path).map_err(|_| "source_unavailable")?;
        let snapshot = read_source_snapshot_bounded(&path, SOURCE_LIMIT, "SPX-I207")
            .map_err(|_| "source_unavailable")?;
        let digest = sha256_digest(snapshot.source().as_bytes());
        Ok(Self {
            path,
            snapshot,
            digest,
        })
    }
    fn unchanged(&self, original: &Path) -> bool {
        canonical_source_path(original).is_ok_and(|path| path == self.path)
            && validate_source_unchanged_bounded(&self.path, &self.snapshot, SOURCE_LIMIT).is_ok()
    }
    fn checked(&self) -> Result<Module, &'static str> {
        let program = crate::check(self.snapshot.source(), &self.path)
            .map_err(|errors| errors.first().map_or("check_failed", |e| e.code))?;
        let entries = inventory(&program)?;
        Ok(Module {
            name: program.module.clone(),
            permits: program.permits.iter().cloned().collect(),
            entries,
        })
    }
}
struct Module {
    name: String,
    permits: BTreeSet<String>,
    entries: Inventory,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    Unchanged,
    Additive,
    Review,
    Breaking,
}
impl Verdict {
    fn label(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Additive => "additive",
            Self::Review => "review",
            Self::Breaking => "breaking",
        }
    }
}

fn classify(left: &Value, right: &Value) -> (Verdict, Vec<&'static str>) {
    let mut reasons = Vec::new();
    if left.is_null() {
        return (Verdict::Additive, vec!["added"]);
    }
    if right.is_null() {
        return (Verdict::Breaking, vec!["removed"]);
    }
    for (field, reason) in [
        ("kind", "kind_changed"),
        ("name", "renamed"),
        ("generics", "generic_parameters_changed"),
        ("parameters", "parameters_changed"),
        ("result", "result_changed"),
        ("members", "members_changed"),
        ("failure", "failure_changed"),
        ("transfer", "transfer_changed"),
        ("interface", "interface_changed"),
    ] {
        if left[field] != right[field] {
            reasons.push(reason);
        }
    }
    if reasons.is_empty() && left["signature"] != right["signature"] {
        reasons.push("signature_changed");
    }
    if left["kind"] == "variant" && right["kind"] == "variant" {
        let cases = |entry: &Value| {
            entry["members"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["kind"] == "case")
                .count()
        };
        if cases(right) > cases(left) {
            reasons.push("case_added");
        }
    }
    let previous = left["effects"].as_array().unwrap();
    let current = right["effects"].as_array().unwrap();
    if current.iter().any(|e| !previous.contains(e)) {
        reasons.push("effect_added");
    }
    let verdict = if reasons.is_empty() {
        Verdict::Review
    } else {
        Verdict::Breaking
    };
    if previous.iter().any(|e| !current.contains(e)) {
        reasons.push("effect_removed");
    }
    for (field, reason) in [
        ("requires", "preconditions_changed"),
        ("ensures", "postconditions_changed"),
        ("invariants", "invariants_changed"),
    ] {
        if left[field] != right[field] {
            reasons.push(reason);
        }
    }
    if reasons.is_empty() {
        reasons.push("representation_changed");
    }
    (verdict, reasons)
}

fn difference(old: &Module, new: &Module) -> Value {
    let mut verdict = Verdict::Unchanged;
    let mut reasons = Vec::new();
    if old.name != new.name {
        verdict = Verdict::Breaking;
        reasons.push("module_renamed");
    }
    if !new.permits.is_subset(&old.permits) {
        verdict = Verdict::Breaking;
        reasons.push("permit_added");
    }
    if !old.permits.is_subset(&new.permits) {
        verdict = verdict.max(Verdict::Review);
        reasons.push("permit_removed");
    }
    let mut changes = Vec::new();
    let ids: BTreeSet<_> = old.entries.keys().chain(new.entries.keys()).collect();
    for id in ids {
        let left = old.entries.get(id).unwrap_or(&Value::Null);
        let right = new.entries.get(id).unwrap_or(&Value::Null);
        if left == right {
            continue;
        }
        let (severity, why) = classify(left, right);
        verdict = verdict.max(severity);
        changes.push(
            json!({"id":id,"verdict":severity.label(),"reasons":why,"before":left,"after":right}),
        );
    }
    json!({"schema":SCHEMA,"verdict":verdict.label(),"reasons":reasons,
        "before":{"module":old.name,"permits":old.permits,"declarations":old.entries.len()},
        "after":{"module":new.name,"permits":new.permits,"declarations":new.entries.len()},
        "changes":changes})
}

fn unavailable(side: &str, reason: &str) -> Value {
    json!({"schema":SCHEMA,"verdict":"unavailable","side":side,"reason":reason,"changes":[]})
}

/// Render one JSON line, returning whether both interfaces were available.
/// The report describes declared structure. It grants no publishing authority.
pub fn compare_files(
    before: &Path,
    after: &Path,
    expect: Option<&str>,
    max_bytes: usize,
) -> Result<(String, bool), &'static str> {
    if !(1..=super::super::lookup::MAX_BYTES).contains(&max_bytes) {
        return Err("invalid output budget");
    }
    let old = Input::open(before);
    let new = Input::open(after);
    let mut report = match (&old, &new) {
        (Err(reason), _) => unavailable("before", reason),
        (_, Err(reason)) => unavailable("after", reason),
        (Ok(a), Ok(_)) if expect.is_some_and(|digest| digest != a.digest) => {
            unavailable("before", "stale_digest")
        }
        (Ok(a), Ok(b)) => match a.checked() {
            Err(reason) => unavailable("before", reason),
            Ok(left) => match b.checked() {
                Err(reason) => unavailable("after", reason),
                Ok(right) => difference(&left, &right),
            },
        },
    };
    report["before_digest"] = json!(old.as_ref().ok().map(|input| &input.digest));
    report["after_digest"] = json!(new.as_ref().ok().map(|input| &input.digest));
    let mut line = format!("{report}\n");
    let left = old.as_ref().is_ok_and(|input| !input.unchanged(before));
    let right = new.as_ref().is_ok_and(|input| !input.unchanged(after));
    if left || right {
        report = unavailable(if left { "before" } else { "after" }, "source_changed");
        line = format!("{report}\n");
    }
    if line.len() > max_bytes {
        return Err("interface diff exceeds --max-bytes");
    }
    Ok((line, report["verdict"] != "unavailable"))
}
