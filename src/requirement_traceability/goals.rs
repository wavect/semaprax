//! Project goals bind declared intent to individual compiler-derived contract
//! obligations. Input contains selectors only. It cannot supply evidence.
use super::{
    aggregate, capacity, classify, consistency, invalid, CriterionStatus, Requirement,
    RequirementSatisfaction, MAX_REQUIREMENT_CRITERIA, MAX_REQUIREMENT_ID_BYTES,
    MAX_REQUIREMENT_REPORT_BYTES,
};
use crate::assurance_manifest::{
    obligation_id, project as assurance, AssuranceClass, ObligationKind,
};
use crate::diagnostic::Diagnostic;
use crate::project::ProjectRevision;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const REQUEST_SCHEMA: &str = "semaprax.project-goals.v1";
pub const CATALOG_SCHEMA: &str = "semaprax.project-goal-catalog.v1";
pub const REPORT_SCHEMA: &str = "semaprax.project-goal-report.v1";
pub const INPUT_LIMIT: usize = 1 << 20;
const NONCLAIMS: [&str; 4] = [
    "natural_language_is_not_evidence",
    "runtime_guard_is_not_proof",
    "no_target_or_test_execution",
    "no_publication_authority",
];
type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    project_revision: String,
    goals: Vec<Goal>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Goal {
    id: String,
    title: String,
    verified_by: Vec<Link>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    declaration_id: String,
    kind: String,
    index: usize,
    minimum_class: String,
}

fn contract_kind(kind: &str) -> Option<(ObligationKind, &'static str)> {
    match kind {
        "precondition" => Some((ObligationKind::Precondition, "require")),
        "postcondition" => Some((ObligationKind::Postcondition, "ensure")),
        _ => None,
    }
}

fn subject(declaration: &str, kind: &str, index: usize) -> Result<String> {
    let (kind, prefix) = contract_kind(kind).ok_or_else(|| {
        vec![invalid(
            "goal link must select a precondition or postcondition",
        )]
    })?;
    Ok(obligation_id(
        kind,
        declaration,
        &format!("{prefix}:{index}"),
    ))
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.len() <= MAX_REQUIREMENT_ID_BYTES
        && !s.chars().any(char::is_control)
}

fn parse(input: &[u8]) -> Result<Request> {
    if input.len() > INPUT_LIMIT {
        return Err(vec![capacity("project goals input exceeds 1 MiB")]);
    }
    let malformed = || {
        vec![invalid(
            "expected semaprax.project-goals.v1 with nonempty goals and exact verified_by links",
        )]
    };
    let mut request: Request = serde_json::from_slice(input).map_err(|_| malformed())?;
    if request.schema != REQUEST_SCHEMA
        || request.goals.is_empty()
        || !request
            .project_revision
            .strip_prefix("sha256:")
            .is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
    {
        return Err(malformed());
    }
    if request.goals.len() > MAX_REQUIREMENT_CRITERIA
        || request
            .goals
            .iter()
            .map(|g| g.verified_by.len())
            .sum::<usize>()
            > MAX_REQUIREMENT_CRITERIA
    {
        return Err(vec![capacity(
            "project goals allow at most 256 goals and 256 total links",
        )]);
    }
    // serde also permits a tuple for a struct. Require an object at every level.
    let wire: Value = serde_json::from_slice(input).map_err(|_| malformed())?;
    if !wire["goals"].as_array().is_some_and(|rows| {
        rows.iter().all(|row| {
            row["verified_by"]
                .as_array()
                .is_some_and(|links| links.iter().all(Value::is_object))
        })
    }) {
        return Err(malformed());
    }
    request.goals.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if request.goals.windows(2).any(|p| p[0].id == p[1].id) {
        return Err(vec![consistency("duplicate project goal identity")]);
    }
    for goal in &mut request.goals {
        Requirement::new(&goal.id, &goal.title).map_err(|e| vec![e])?;
        if !valid_name(&goal.id) || goal.title.trim().is_empty() || goal.verified_by.is_empty() {
            return Err(malformed());
        }
        let mut ids = BTreeSet::new();
        for link in &goal.verified_by {
            if !valid_name(&link.declaration_id)
                || link.index >= 65_536
                || AssuranceClass::from_token(&link.minimum_class).is_none()
            {
                return Err(vec![invalid(
                    "invalid contract declaration, clause index or minimum assurance class",
                )]);
            }
            if !ids.insert(subject(&link.declaration_id, &link.kind, link.index)?) {
                return Err(vec![consistency("duplicate contract link within one goal")]);
            }
        }
        goal.verified_by.sort_unstable_by(|a, b| {
            (&a.declaration_id, &a.kind, a.index).cmp(&(&b.declaration_id, &b.kind, b.index))
        });
    }
    Ok(request)
}

struct Inventory {
    digest: Value,
    contracts: BTreeMap<String, Value>,
    coverage: Value,
}

fn inconsistent() -> Vec<Diagnostic> {
    vec![consistency("Project contract obligations disagree with their source owners or structural clause indexes")]
}

fn inventory(revision: &ProjectRevision) -> Result<Inventory> {
    let encoded = assurance::derive(revision, &assurance::ProjectAssuranceOptions::default())?;
    let mut envelope: Value = serde_json::from_str(&encoded).map_err(|_| inconsistent())?;
    let payload = &envelope["payload"];
    if payload["project_revision"] != revision.project_revision() {
        return Err(inconsistent());
    }
    let sources: BTreeMap<_, _> = revision
        .sources()
        .iter()
        .map(|s| (s.path(), s.source_digest()))
        .collect();
    let mut owners = BTreeMap::new();
    for row in payload["coverage"]["selected_source_functions"]
        .as_array()
        .ok_or_else(inconsistent)?
    {
        let id = row["declaration_id"].as_str().ok_or_else(inconsistent)?;
        if owners.insert(id, row).is_some() {
            return Err(inconsistent());
        }
    }
    let mut rows = BTreeMap::new();
    let mut counts = BTreeMap::new();
    for row in payload["obligations"].as_array().ok_or_else(inconsistent)? {
        let kind = row["kind"].as_str().ok_or_else(inconsistent)?;
        if contract_kind(kind).is_none() {
            continue;
        }
        let id = row["id"].as_str().ok_or_else(inconsistent)?;
        let decl = row["declaration_id"].as_str().ok_or_else(inconsistent)?;
        if !valid_name(decl) || rows.insert(id, row).is_some() {
            return Err(inconsistent());
        }
        *counts.entry((decl, kind)).or_insert(0usize) += 1;
    }
    // The assurance envelope sorts by obligation ID, which is not the authored
    // order. Join every structural locator to a real emitted row exactly once.
    let mut contracts = BTreeMap::new();
    for ((decl, kind), count) in counts {
        let owner = owners.get(decl).ok_or_else(inconsistent)?;
        let path = owner["source_path"].as_str().ok_or_else(inconsistent)?;
        let source_digest = sources.get(path).ok_or_else(inconsistent)?;
        for index in 0..count {
            let id = subject(decl, kind, index)?;
            let row = rows.remove(id.as_str()).ok_or_else(inconsistent)?;
            if row["source_path"] != path || row["declaration_id"] != decl || row["kind"] != kind {
                return Err(inconsistent());
            }
            let class = row["classification"]
                .as_str()
                .and_then(AssuranceClass::from_token)
                .ok_or_else(inconsistent)?;
            let contract = json!({"selector":{"declaration_id":decl,"kind":kind,"index":index,"minimum_class":class.token()},
                "obligation_id":id,"classification":class.token(),"source_path":path,"source_digest":source_digest,
                "hir_views":owner["hir_views"]});
            contracts.insert(id, contract);
        }
    }
    if !rows.is_empty() {
        return Err(inconsistent());
    }
    Ok(Inventory {
        digest: envelope["payload_digest"].take(),
        contracts,
        coverage: envelope["payload"]["coverage"].take(),
    })
}

fn render(value: Value) -> Result<String> {
    let mut bytes = value.to_string();
    if bytes.len() >= MAX_REQUIREMENT_REPORT_BYTES {
        return Err(vec![capacity("project goal report exceeds 1 MiB")]);
    }
    bytes.push('\n');
    Ok(bytes)
}

/// Discover exact copyable selectors in one retained, admitted Project.
pub fn catalog(revision: &ProjectRevision) -> Result<String> {
    let inv = inventory(revision)?;
    render(
        json!({"schema":CATALOG_SCHEMA,"project_revision":revision.project_revision(),
        "assurance_digest":inv.digest,"contracts":inv.contracts.into_values().collect::<Vec<_>>(),
        "coverage":inv.coverage,"nonclaims":NONCLAIMS}),
    )
}

pub struct GoalReport {
    json: String,
    strict_passed: bool,
}

impl GoalReport {
    #[must_use]
    pub fn to_json(&self) -> &str {
        &self.json
    }
    #[must_use]
    pub fn strict_passed(&self) -> bool {
        self.strict_passed
    }
}

/// Resolve all goals against one fresh derivation. A stale input cannot
/// account for a current obligation even if its locator was reused.
pub fn evaluate(revision: &ProjectRevision, input: &[u8]) -> Result<GoalReport> {
    let request = parse(input)?;
    let mut inv = inventory(revision)?;
    let stale = request.project_revision != revision.project_revision();
    let mut reverse: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut goals = Vec::new();
    let mut strict_passed = true;
    for goal in request.goals {
        let mut statuses = Vec::new();
        let mut criteria = Vec::new();
        for link in goal.verified_by {
            let id = subject(&link.declaration_id, &link.kind, link.index)?;
            let minimum =
                AssuranceClass::from_token(&link.minimum_class).ok_or_else(inconsistent)?;
            let mut item = json!({"declaration_id":link.declaration_id,"kind":link.kind,"index":link.index,
                "obligation_id":id,"minimum_class":minimum.token(),"classification":null,
                "source_path":null,"source_digest":null});
            let status = if stale {
                CriterionStatus::Stale
            } else if let Some(contract) = inv.contracts.get(&id) {
                let class = contract["classification"]
                    .as_str()
                    .and_then(AssuranceClass::from_token)
                    .ok_or_else(inconsistent)?;
                for key in ["classification", "source_path", "source_digest"] {
                    item[key] = contract[key].clone();
                }
                reverse.entry(id).or_default().push(goal.id.clone());
                classify(class, minimum)
            } else {
                CriterionStatus::Dangling
            };
            item["status"] = json!(status.token());
            statuses.push(status);
            criteria.push(item);
        }
        let satisfaction = aggregate(&statuses);
        strict_passed &= satisfaction == RequirementSatisfaction::Satisfied;
        goals.push(json!({"id":goal.id,"title":goal.title,"satisfaction":satisfaction.token(),"criteria":criteria}));
    }
    let mut unlinked = Vec::new();
    let mut contracts = Vec::new();
    for (id, mut contract) in inv.contracts {
        let ids = reverse.remove(&id).unwrap_or_default();
        if ids.is_empty() {
            unlinked.push(id);
        }
        contract["goal_ids"] = json!(ids);
        contracts.push(contract);
    }
    strict_passed &= unlinked.is_empty();
    for key in [
        "unselected_source_function_ids",
        "synthetic_function_ids_without_source_owner",
    ] {
        strict_passed &= inv.coverage[key]
            .as_array()
            .ok_or_else(inconsistent)?
            .is_empty();
    }
    inv.coverage["contracts"] = Value::Array(contracts);
    inv.coverage["unlinked"] = json!(unlinked);
    let json = render(
        json!({"schema":REPORT_SCHEMA,"project_revision":revision.project_revision(),
        "requested_revision":request.project_revision,"assurance_digest":inv.digest,
        "strict_passed":strict_passed,"goals":goals,"coverage":inv.coverage,"nonclaims":NONCLAIMS}),
    )?;
    Ok(GoalReport {
        json,
        strict_passed,
    })
}
