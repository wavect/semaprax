//! Dependency-complete logical index for the replayed LAW-04 law inventory.
//!
//! Its task digests exclude Project/source bytes; those remain mandatory in
//! each freshly minted evidence record. Only checked normalized law meanings,
//! declared assumption owners and transitive prerequisite laws contribute to
//! logical reuse. No law proof is created by this index.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{invalid, wire, LawRow, LawSet, Result};

pub const SCHEMA: &str = "semaprax.law-proof-dependency-index.v1";
const DIGEST_DOMAIN: &[u8] = b"semaprax.law-proof-dependency.v1\0";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyRow {
    pub semantic_digest: String,
    pub logical_digest: String,
    pub assumption_ids: Vec<String>,
    pub requires_laws: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyIndex {
    pub schema: String,
    pub proof_profile: String,
    /// Current association only; it is deliberately outside logical digests.
    pub project_revision: String,
    pub program_root: String,
    pub laws: BTreeMap<String, DependencyRow>,
}

impl DependencyIndex {
    pub fn logical_digest(&self, law_id: &str) -> Option<&str> {
        self.laws.get(law_id).map(|row| row.logical_digest.as_str())
    }

    pub fn to_json(&self) -> Result<String> {
        wire::canonical(self)
    }

    /// Select exact transitive prerequisites and return them in canonical
    /// dependency order. Reject missing and cyclic edges even for a caller
    /// constructed index; no solver work should start from an incomplete plan.
    pub fn ordered_closure(&self, selected: &[String]) -> Result<Vec<String>> {
        if selected.is_empty() || selected.len() > super::MAX_LAWS {
            return Err(invalid(
                "selected law dependency closure is empty or over capacity",
            ));
        }
        let mut pending = selected.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let mut closure = BTreeSet::new();
        while let Some(id) = pending.pop_first() {
            if !closure.insert(id) {
                continue;
            }
            if closure.len() > super::MAX_LAWS {
                return Err(invalid("selected law dependency closure exceeds capacity"));
            }
            let row = self
                .laws
                .get(id)
                .ok_or_else(|| invalid("selected law dependency is absent"))?;
            pending.extend(row.requires_laws.iter().map(String::as_str));
        }
        let mut order = Vec::with_capacity(closure.len());
        visit_dependencies(
            closure
                .into_iter()
                .map(|id| (id, self.laws[id].requires_laws.as_slice())),
            "selected law dependency is cyclic or absent",
            |id| {
                order.push(id.to_owned());
                Ok(())
            },
        )?;
        Ok(order)
    }
}

// Both callers supply unique law IDs. Preserve the old sorted rounds: a newly
// unlocked law must wait for *all* members of the current round, including
// lexically later IDs. Only the original rows determine digest input order.
fn visit_dependencies<'a>(
    rows: impl Iterator<Item = (&'a str, &'a [String])>,
    unresolved: &str,
    mut visit: impl FnMut(&'a str) -> Result<()>,
) -> Result<()> {
    let mut remaining = BTreeMap::new();
    let mut dependents = BTreeMap::<&str, Vec<&str>>::new();
    let mut ready = Vec::new();
    for (id, requirements) in rows {
        remaining.insert(id, requirements.len());
        if requirements.is_empty() {
            ready.push(id);
        }
        for required in requirements {
            dependents.entry(required).or_default().push(id);
        }
    }
    let mut visited = 0;
    let mut next = Vec::new();
    while !ready.is_empty() {
        ready.sort_unstable();
        for id in ready.drain(..) {
            visit(id)?;
            visited += 1;
            for &dependent in dependents.get(id).into_iter().flatten() {
                let count = remaining.get_mut(dependent).expect("registered dependent");
                *count -= 1;
                if *count == 0 {
                    next.push(dependent);
                }
            }
        }
        std::mem::swap(&mut ready, &mut next);
    }
    if visited != remaining.len() {
        return Err(invalid(unresolved));
    }
    Ok(())
}

/// Recompute a deterministic topological index from the checked LawSet. A
/// missing or cyclic edge is refused even if a caller supplies a stale row.
pub fn derive(laws: &LawSet) -> Result<DependencyIndex> {
    let mut assumption_owners = BTreeMap::<&str, &str>::new();
    for module in &laws.payload.modules {
        for assumption in &module.assumptions {
            if assumption_owners
                .insert(assumption.as_str(), module.module_id.as_str())
                .is_some()
            {
                return Err(invalid(
                    "duplicate assumption owner in law dependency index",
                ));
            }
        }
    }
    let mut source = BTreeMap::<&str, &LawRow>::new();
    for row in &laws.payload.laws {
        if source.insert(row.definition.law_id.as_str(), row).is_some() {
            return Err(invalid("duplicate law in dependency index"));
        }
    }
    let mut indexed = BTreeMap::<String, DependencyRow>::new();
    visit_dependencies(
        source
            .iter()
            .map(|(&id, row)| (id, row.definition.requires_laws.as_slice())),
        "missing or cyclic law dependency in checked inventory",
        |id| {
            let row = source[id];
            let assumptions = row
                .definition
                .assumption_ids
                .iter()
                .map(|assumption| {
                    assumption_owners
                        .get(assumption.as_str())
                        .map(|owner| json!([assumption, owner]))
                        .ok_or_else(|| invalid("law assumption owner is missing"))
                })
                .collect::<Result<Vec<_>>>()?;
            let required = row
                .definition
                .requires_laws
                .iter()
                .map(|required| {
                    indexed
                        .get(required)
                        .map(|dependency| json!([required, dependency.logical_digest]))
                        .ok_or_else(|| invalid("prerequisite law is missing"))
                })
                .collect::<Result<Vec<_>>>()?;
            let logical_digest = wire::digest(
                DIGEST_DOMAIN,
                &wire::canonical(&json!({
                    "proof_profile": laws.payload.proof_profile,
                    "module_id": row.module_id,
                    "semantic_digest": row.semantic_digest,
                    "assumptions": assumptions,
                    "requires_laws": required,
                }))?,
            );
            indexed.insert(
                id.into(),
                DependencyRow {
                    semantic_digest: row.semantic_digest.clone(),
                    logical_digest,
                    assumption_ids: row.definition.assumption_ids.clone(),
                    requires_laws: row.definition.requires_laws.clone(),
                },
            );
            Ok(())
        },
    )?;
    Ok(DependencyIndex {
        schema: SCHEMA.into(),
        proof_profile: laws.payload.proof_profile.clone(),
        project_revision: laws.payload.project_revision.clone(),
        program_root: laws.payload.program_root.clone(),
        laws: indexed,
    })
}
