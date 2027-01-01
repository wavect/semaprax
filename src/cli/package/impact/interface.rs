//! Body-free comparison of independently verified package subjects.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use semaprax::package_lock_v3::VerifiedDependencySubject;
use serde_json::{json, Value};

/// One provider: what a consumer can import, and the rest of the package.
struct Surface {
    module: String,
    public: BTreeMap<String, Value>,
    private: BTreeMap<String, Value>,
    /// The effect ceiling of a declared interface. `None` for a package that
    /// keeps every written identity importable.
    effects: Option<Vec<String>>,
}

fn inventory(source: &str) -> Result<Surface, String> {
    if source.len() > semaprax::package_report_v2::MAX_SOURCE_BYTES {
        return Err("provider source exceeds limit".into());
    }
    let (program, comments) = semaprax::parse_with_comments(source, Path::new("provider.spx"))
        .map_err(|error| error.code.to_owned())?;
    semaprax::check(source, Path::new("provider.spx")).map_err(|errors| {
        errors
            .first()
            .map_or("provider check failed".into(), |e| e.code.to_owned())
    })?;
    let doc = semaprax::doc::document(&program, &comments);
    let mut entries = BTreeMap::new();
    for entry in doc.entries.into_iter().filter(|entry| entry.persistent) {
        if !matches!(
            entry.kind,
            "function" | "record" | "variant" | "class" | "resource" | "protocol"
        ) {
            continue;
        }
        let values = |label| {
            entry
                .facts
                .iter()
                .find(|fact| fact.label == label)
                .map_or_else(Vec::new, |fact| fact.values.clone())
        };
        let parameters = values("Parameters");
        let generics = values("Type parameters");
        let result = values("Returns");
        let effects = values("Effects");
        let requires = values("Requires");
        let ensures = values("Ensures");
        let invariants = values("Invariants");
        let members: Vec<_> = entry
            .members
            .iter()
            .map(|member| {
                json!({
                    "id": member.persistent.then_some(&member.id), "kind": member.kind,
                    "name": member.name, "signature": member.text
                })
            })
            .collect();
        let value = json!({"kind":entry.kind,"name":entry.name,"signature":entry.signature,
            "parameters":parameters,"generics":generics,"result":result,"effects":effects,
            "requires":requires,"ensures":ensures,"invariants":invariants,"members":members});
        if entries.insert(entry.id, value).is_some() {
            return Err("duplicate provider identity".into());
        }
    }
    let exports = program.exports.as_deref();
    let (public, private) = entries
        .into_iter()
        .partition(|(id, _)| exports.is_none_or(|exports| exports.exposes(id)));
    Ok(Surface {
        module: program.module.clone(),
        public,
        private,
        effects: exports.map(|exports| exports.effects.clone()),
    })
}

/// The subjects are already authenticated by the caller; this is descriptive,
/// not a proof of semantic compatibility or permission to update a lock.
pub(super) fn compare(
    base: &VerifiedDependencySubject,
    candidate: &VerifiedDependencySubject,
) -> Result<Value, String> {
    if base.coordinate.package != candidate.coordinate.package {
        return Err("provider package changed".into());
    }
    let left = inventory(&base.canonical_source);
    let right = inventory(&candidate.canonical_source);
    let context = json!({
        "before": {"version":base.coordinate.version,"subject":base.subject_digest,
            "source_revision":base.source_revision,"capabilities":base.capabilities,"targets":base.targets,
            "dependencies":base.dependencies.iter().map(|d| json!({"package":d.package,"range":d.range})).collect::<Vec<_>>()},
        "after": {"version":candidate.coordinate.version,"subject":candidate.subject_digest,
            "source_revision":candidate.source_revision,"capabilities":candidate.capabilities,"targets":candidate.targets,
            "dependencies":candidate.dependencies.iter().map(|d| json!({"package":d.package,"range":d.range})).collect::<Vec<_>>()},
    });
    let (before, after) = match (left, right) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            return Ok(
                json!({"schema":"semaprax.package-interface-impact.v1", "status":"unknown",
            "before_error":a.err(),"after_error":b.err(),"changes":[],"context":context,
            "limitations":["unsupported provider interface", "no compatibility proof or update authority"]}),
            )
        }
    };
    let (old, new) = (&before.public, &after.public);
    let mut changes = Vec::new();
    let ids: BTreeSet<_> = old.keys().chain(new.keys()).collect();
    for id in ids {
        let a = old.get(id);
        let b = new.get(id);
        if a == b {
            continue;
        }
        let mut reasons = Vec::new();
        let mut status = "review";
        match (a, b) {
            (None, Some(_)) => {
                status = "added";
                reasons.push("identity_added");
            }
            (Some(_), None) => {
                status = "breaking";
                reasons.push("identity_removed");
            }
            (Some(a), Some(b)) => {
                if a["kind"] != b["kind"] {
                    status = "breaking";
                    reasons.push("kind_changed");
                }
                if a["name"] != b["name"] {
                    reasons.push("spelling_changed");
                }
                for (field, reason) in [
                    ("parameters", "parameters_changed"),
                    ("result", "result_changed"),
                    ("generics", "generics_changed"),
                    ("members", "members_changed"),
                    ("invariants", "invariants_changed"),
                    ("requires", "requirements_changed_unknown"),
                    ("ensures", "guarantees_changed_unknown"),
                ] {
                    if a[field] != b[field] {
                        reasons.push(reason);
                    }
                }
                let before = a["effects"].as_array().expect("effect array");
                let after = b["effects"].as_array().expect("effect array");
                if after.iter().any(|effect| !before.contains(effect)) {
                    reasons.push("effect_added");
                }
                if before.iter().any(|effect| !after.contains(effect)) {
                    reasons.push("effect_removed");
                }
                if reasons.is_empty() {
                    reasons.push("signature_changed");
                }
            }
            _ => unreachable!(),
        }
        changes.push(json!({"id":id,"status":status,"reasons":reasons,"before":a,"after":b}));
    }
    let status = if changes.iter().any(|row| row["status"] == "breaking") {
        "breaking"
    } else if changes.iter().any(|row| row["status"] == "review")
        || before.module != after.module
        || before.effects != after.effects
        || base.dependencies != candidate.dependencies
        || base.capabilities != candidate.capabilities
        || base.targets != candidate.targets
    {
        "review"
    } else if changes.is_empty() {
        "unchanged"
    } else {
        "additive"
    };
    // A private change is no interface change, but it is no silent one either.
    let private_changes: Vec<_> = before
        .private
        .keys()
        .chain(after.private.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|id| before.private.get(*id) != after.private.get(*id))
        .collect();
    let side = |surface: &Surface| {
        json!({"status":if surface.effects.is_some() {"declared"} else {"every_written_identity"},
            "effects":surface.effects,"public":surface.public.len(),"private":surface.private.len()})
    };
    Ok(
        json!({"schema":"semaprax.package-interface-impact.v1","status":status,
        "before_module":before.module,"after_module":after.module,"changes":changes,"context":context,
        "before_interface":side(&before),"after_interface":side(&after),
        "private_declaration_changes":private_changes,
        "limitations":["structural comparison only", "contract implication and consumer compatibility not proved",
                       "changes cover what a consumer can import", "private bodies are not compared",
                       "no update authority"]}),
    )
}
