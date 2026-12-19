//! Bounded read-only law diagnostics over an independently replayed report.
//! A failed law is an implementation/proof repair target; changing its intent
//! requires the separate protected-law review route.
use super::{invalid, verify_report, wire, LawPolicy, LawSet, Result};
use crate::assurance_manifest::VerifiedProjectProof;
use crate::diagnostic::Diagnostic;
use crate::project::ProjectRevision;
use serde_json::{json, Value};

pub const SUMMARY_SCHEMA: &str = "semaprax.law-workflow-summary.v1";
pub const DETAIL_SCHEMA: &str = "semaprax.law-workflow-detail.v1";
pub const STRICT_SUMMARY_SCHEMA: &str = "semaprax.strict-law-workflow-summary.v1";
pub const STRICT_DETAIL_SCHEMA: &str = "semaprax.strict-law-workflow-detail.v1";
const MAX_PAGE: usize = 64;
const MAX_VIEW_BYTES: usize = 64 * 1024;

pub(super) fn bounded(value: &Value, max_bytes: usize) -> Result<String> {
    if !(256..=MAX_VIEW_BYTES).contains(&max_bytes) {
        return Err(vec![Diagnostic::io(
            "SPX-LW130",
            "law workflow byte budget must be between 256 and 65536",
        )]);
    }
    let text = wire::canonical(value)?;
    if text.len() > max_bytes {
        return Err(vec![Diagnostic::io(
            "SPX-LW130",
            "law workflow view exceeds the selected byte budget",
        )]);
    }
    Ok(text)
}

fn checked<'a>(
    report: &'a str,
    revision: &ProjectRevision,
    candidate: &LawSet,
    policy: &LawPolicy,
) -> Result<Value> {
    verify_report(report, revision, candidate, policy)?;
    wire::report_value(report)
}

/// Page stable law identities and verdicts. Counts and the whole-report
/// acceptance verdict are repeated on every page and never truncated.
pub fn summary(
    report: &str,
    revision: &ProjectRevision,
    candidate: &LawSet,
    policy: &LawPolicy,
    offset: usize,
    limit: usize,
    max_bytes: usize,
) -> Result<String> {
    if limit == 0 || limit > MAX_PAGE {
        return Err(vec![Diagnostic::io(
            "SPX-LW130",
            "law workflow page limit must be between 1 and 64",
        )]);
    }
    let payload = checked(report, revision, candidate, policy)?;
    let laws = payload["laws"]
        .as_array()
        .ok_or_else(|| invalid("verified law report lacks law rows"))?;
    if offset > laws.len() {
        return Err(vec![Diagnostic::io(
            "SPX-LW130",
            "law workflow page offset exceeds required inventory",
        )]);
    }
    let page = laws
        .iter()
        .skip(offset)
        .take(limit)
        .map(|law| {
            json!({
                "law_id": law["law_id"], "status": law["status"],
                "reason": law["reason"], "obligation_id": law["obligation_id"],
            })
        })
        .collect::<Vec<_>>();
    bounded(
        &json!({
            "schema": SUMMARY_SCHEMA,
            "candidate_revision": payload["project_revision"],
            "candidate_inventory_digest": payload["candidate_inventory_digest"],
            "protected_baseline_digest": payload["protected_baseline_digest"],
            "accepted": payload["accepted"], "counts": payload["counts"],
            "offset": offset, "returned": page.len(), "total": laws.len(),
            "next_offset": if offset + page.len() < laws.len() { Some(offset + page.len()) } else { None },
            "laws": page,
            "detail_method": "law_set::workflow::detail",
            "source_authority": false,
        }),
        max_bytes,
    )
}

/// Retrieve one exact law row after full report replay. The typed target never
/// proposes weakening a specification or counts fewer laws as improvement.
pub fn detail(
    report: &str,
    revision: &ProjectRevision,
    candidate: &LawSet,
    policy: &LawPolicy,
    law_id: &str,
    max_bytes: usize,
) -> Result<String> {
    let payload = checked(report, revision, candidate, policy)?;
    let row = payload["laws"]
        .as_array()
        .and_then(|laws| laws.iter().find(|row| row["law_id"] == law_id))
        .ok_or_else(|| invalid("law is absent from the protected required inventory"))?;
    bounded(
        &json!({
            "schema": DETAIL_SCHEMA,
            "candidate_revision": payload["project_revision"],
            "candidate_inventory_digest": payload["candidate_inventory_digest"],
            "protected_baseline_digest": payload["protected_baseline_digest"],
            "accepted": payload["accepted"], "counts": payload["counts"],
            "law": row,
            "repair_target": "implementation_or_proof",
            "specification_change_path": "protected_law_review",
            "source_authority": false,
        }),
        max_bytes,
    )
}

fn checked_strict(
    report: &str,
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &super::strict::StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
    native_proofs: &[super::native_proof::VerifiedLawProof],
) -> Result<Value> {
    if report.len() > super::MAX_BYTES {
        return Err(super::capacity());
    }
    let expected =
        super::strict::derive_with_native_proofs(revision, laws, policy, proofs, native_proofs)?;
    if report != expected {
        return Err(super::drift(
            "strict law workflow report differs from exact checked evidence replay",
        ));
    }
    serde_json::from_str(&expected).map_err(|_| invalid("derived strict law report is malformed"))
}

/// Exact proof-bearing strict report projection. Independently held opaque
/// proof tokens are required to rederive the verdict, including failures.
pub fn strict_summary(
    report: &str,
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &super::strict::StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
    native_proofs: &[super::native_proof::VerifiedLawProof],
    offset: usize,
    limit: usize,
    max_bytes: usize,
) -> Result<String> {
    if limit == 0 || limit > MAX_PAGE {
        return Err(vec![Diagnostic::io(
            "SPX-LW130",
            "law workflow page limit must be between 1 and 64",
        )]);
    }
    let value = checked_strict(report, revision, laws, policy, proofs, native_proofs)?;
    let rows = value["laws"]
        .as_array()
        .ok_or_else(|| invalid("derived strict law report lacks law rows"))?;
    if offset > rows.len() {
        return Err(vec![Diagnostic::io(
            "SPX-LW130",
            "law workflow page offset exceeds required inventory",
        )]);
    }
    let page = rows
        .iter()
        .skip(offset)
        .take(limit)
        .map(|row| {
            json!({
                "law_id": row["law_id"], "satisfied": row["satisfied"],
                "failure": row["failure"], "obligation_id": row["obligation_id"],
            })
        })
        .collect::<Vec<_>>();
    bounded(
        &json!({
            "schema": STRICT_SUMMARY_SCHEMA,
            "candidate_revision": value["project_revision"],
            "policy_digest": value["policy_digest"],
            "law_digest": value["law_digest"],
            "accepted": value["accepted"], "counts": value["counts"],
            "offset": offset, "returned": page.len(), "total": rows.len(),
            "next_offset": if offset + page.len() < rows.len() { Some(offset + page.len()) } else { None },
            "laws": page,
            "detail_method": "law_set::workflow::strict_detail",
            "source_authority": false,
        }),
        max_bytes,
    )
}

pub fn strict_detail(
    report: &str,
    revision: &ProjectRevision,
    laws: &LawSet,
    policy: &super::strict::StrictLawPolicy,
    proofs: &[VerifiedProjectProof],
    native_proofs: &[super::native_proof::VerifiedLawProof],
    law_id: &str,
    max_bytes: usize,
) -> Result<String> {
    let value = checked_strict(report, revision, laws, policy, proofs, native_proofs)?;
    let row = value["laws"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["law_id"] == law_id))
        .ok_or_else(|| invalid("law is absent from the strict required inventory"))?;
    bounded(
        &json!({
            "schema": STRICT_DETAIL_SCHEMA,
            "candidate_revision": value["project_revision"],
            "policy_digest": value["policy_digest"],
            "law_digest": value["law_digest"],
            "accepted": value["accepted"], "counts": value["counts"],
            "law": row,
            "repair_target": "implementation_or_proof",
            "specification_change_path": "protected_law_review",
            "source_authority": false,
        }),
        max_bytes,
    )
}

/// Snapshot of *diagnostic facts* from strict replay. It contains neither
/// proof tokens nor witness values and has no wire constructor.
pub struct StrictSnapshot {
    laws_digest: String,
    id: String,
    revision: String,
    policy: String,
    accepted: bool,
    counts: Value,
    rows: std::collections::BTreeMap<String, Value>,
}

impl StrictSnapshot {
    pub fn capture(
        report: &str,
        revision: &ProjectRevision,
        laws: &LawSet,
        policy: &super::strict::StrictLawPolicy,
        proofs: &[VerifiedProjectProof],
        native_proofs: &[super::native_proof::VerifiedLawProof],
    ) -> Result<Self> {
        if report.len() > super::MAX_BYTES {
            return Err(super::capacity());
        }
        let (expected, statuses) =
            super::strict::derive_with_inventory(revision, laws, policy, proofs, native_proofs)?;
        if expected != report {
            return Err(super::drift(
                "law snapshot differs from strict evidence replay",
            ));
        }
        let checked: Value =
            serde_json::from_str(&expected).map_err(|_| invalid("malformed strict report"))?;
        let entries = statuses["laws"]
            .as_array()
            .ok_or_else(|| invalid("missing law statuses"))?;
        let strict_rows = checked["laws"]
            .as_array()
            .ok_or_else(|| invalid("missing strict laws"))?;
        if entries.len() != strict_rows.len() {
            return Err(invalid("law inventory differs from strict report"));
        }
        let mut rows = std::collections::BTreeMap::new();
        for (row, status) in strict_rows.iter().zip(entries) {
            let id = row["law_id"]
                .as_str()
                .ok_or_else(|| invalid("missing law id"))?;
            if status["law_id"] != id {
                return Err(invalid("inconsistent strict law order"));
            }
            let mut summary = json!({
                "semantic_digest":row["semantic_digest"], "obligation_id":row["obligation_id"],
                "satisfied":row["satisfied"], "failure":row["failure"],
                "status":status["status"],"reason":status["reason"],
            });
            if let Some(super::LawSelector::Contract {
                declaration_id,
                clause,
                proposition,
            }) = laws
                .payload
                .laws
                .iter()
                .find(|r| r.definition.law_id == id)
                .map(|r| &r.definition.selector)
            {
                let mut context =
                    contract_context(revision, declaration_id, clause.clone(), proposition)?;
                if let Some(fields) = context.as_object_mut() {
                    // A location-only move must not invalidate an unchanged goal.
                    fields.remove("implementation");
                    summary["context_digest"] = json!(wire::digest(
                        b"semaprax.strict-context.v1\0",
                        &wire::canonical(&context)?
                    ));
                }
            }
            if rows.insert(id.to_owned(), summary).is_some() {
                return Err(invalid("duplicate strict law"));
            }
        }
        Ok(Self {
            laws_digest: laws.digest().into(),
            id: wire::digest(b"semaprax.strict-law-snapshot.v1\0", report),
            revision: revision.project_revision().to_owned(),
            policy: policy.digest().to_owned(),
            accepted: checked["accepted"] == true,
            counts: checked["counts"].clone(),
            rows,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The caller holds both snapshots. The two handles bind every page to the
    /// same pair, including two attempts at the same revision with different evidence.
    pub fn changes_from(
        &self,
        base: &Self,
        expected_base: &str,
        expected_current: &str,
        offset: usize,
        limit: usize,
        max_bytes: usize,
    ) -> Result<String> {
        if base.id != expected_base || self.id != expected_current || self.policy != base.policy {
            return Err(super::drift("law delta snapshot or host policy changed"));
        }
        if !(1..=MAX_PAGE).contains(&limit) {
            return Err(vec![Diagnostic::io(
                "SPX-LW130",
                "invalid law delta page limit",
            )]);
        }
        let ids = self
            .rows
            .keys()
            .chain(base.rows.keys())
            .collect::<std::collections::BTreeSet<_>>();
        let mut page = Vec::new();
        let mut unchanged = 0;
        let mut total = 0;
        for id in ids {
            let old = base.rows.get(id);
            let current = self.rows.get(id);
            // Reusing a spelling with different checked meaning is two events.
            if let (Some(a), Some(b)) = (old, current) {
                if a["semantic_digest"] != b["semantic_digest"] {
                    for (change, value) in [("removed", None), ("added", Some(b))] {
                        if total >= offset && page.len() < limit {
                            page.push(json!({"law_id":id,"change":change,"current":value}));
                        }
                        total += 1;
                    }
                    continue;
                }
            }
            let kind = match (old, current) {
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                (Some(a), Some(b)) if a == b => {
                    unchanged += 1;
                    continue;
                }
                (Some(_), Some(b))
                    if b["status"] == "unsupported" || b["attempt"] == "unsupported" =>
                {
                    "unsupported"
                }
                (Some(a), Some(b)) if a["satisfied"] == false && b["satisfied"] == true => {
                    "resolved"
                }
                _ => "changed",
            };
            if total >= offset && page.len() < limit {
                page.push(json!({"law_id":id,"change":kind,"current":current}));
            }
            total += 1;
        }
        if offset > total {
            return Err(vec![Diagnostic::io(
                "SPX-LW130",
                "invalid law delta offset",
            )]);
        }
        let end = offset + page.len();
        bounded(
            &json!({
                "schema":"semaprax.strict-law-delta.v1","base":base.id,"current":self.id,
                "base_revision":base.revision,"candidate_revision":self.revision,"policy_digest":self.policy,
                "accepted":self.accepted,"counts":self.counts,"unchanged":unchanged,
                "offset":offset,"total_changes":total,"omitted":total-page.len(),
                "next_offset":(end<total).then_some(end),"changes":page,
                "detail_method":"law_set::workflow::strict_detail","source_authority":false,
                "publication_authority":false
            }),
            max_bytes,
        )
    }
}

impl StrictSnapshot {
    // Only the installed evaluator can attach its own disposition. No client
    // JSON or witness value is ever used to construct a retained row.
    pub(super) fn record_attempt(&mut self, law: &str, outcome: &str) -> Result<()> {
        let row = self
            .rows
            .get_mut(law)
            .ok_or_else(|| invalid("missing selected law"))?;
        row["attempt"] = json!(outcome);
        self.id = wire::digest(
            b"semaprax.strict-law-attempt.v1\0",
            &wire::canonical(&json!([self.id, law, outcome]))?,
        );
        Ok(())
    }

    /// Expand exactly one current row. The host retains both the revision and
    /// LawSet, so even the same law ID cannot be expanded from unrelated bytes.
    pub fn expand(
        &self,
        revision: &ProjectRevision,
        laws: &LawSet,
        expected: &str,
        law: &str,
        max_bytes: usize,
    ) -> Result<String> {
        if self.id != expected
            || self.revision != revision.project_revision()
            || self.laws_digest != laws.digest()
        {
            return Err(super::drift("law expansion requires the retained view"));
        }
        let row = self
            .rows
            .get(law)
            .ok_or_else(|| invalid("unknown snapshot law"))?;
        let definition = laws
            .payload
            .laws
            .iter()
            .find(|r| r.definition.law_id == law);
        let mut goal = Value::Null;
        if let Some(record) = definition {
            match &record.definition.selector {
                super::LawSelector::Contract {
                    declaration_id,
                    clause,
                    proposition,
                } => {
                    goal = contract_context(revision, declaration_id, clause.clone(), proposition)?;
                }
                super::LawSelector::ScalarRelational {
                    binders,
                    proposition,
                } => {
                    goal = json!({"predicate":proposition,"bindings":binders,"guards":[],"prior_facts":[],"implementation":null});
                }
                _ => {}
            }
        }
        bounded(
            &json!({"schema":"semaprax.strict-law-expansion.v1","current":self.id,
            "candidate_revision":self.revision,"policy_digest":self.policy,"accepted":self.accepted,
            "counts":self.counts,"law_id":law,"row":row,"goal":goal,"omitted":self.rows.len().saturating_sub(1),
            "witness_values":"redacted","source_authority":false,"publication_authority":false}),
            max_bytes,
        )
    }
}

pub(super) fn contract_context(
    revision: &ProjectRevision,
    id: &str,
    clause: super::ContractKind,
    predicate: &str,
) -> Result<Value> {
    use super::ContractKind;
    let mut answer = None;
    for src in revision.sources() {
        if src.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        let program = crate::parse(src.source(), src.path())
            .map_err(|_| invalid("unreadable checked source"))?;
        for f in program.functions.iter().filter(|f| f.stable_id == id) {
            let post = clause == ContractKind::Postcondition;
            let clauses = if post { &f.ensures } else { &f.requires };
            let matches = clauses
                .iter()
                .enumerate()
                .filter(|(_, e)| crate::format::expr(e, 0) == predicate)
                .collect::<Vec<_>>();
            if matches.len() != 1 || answer.is_some() {
                return Ok(Value::Null);
            }
            let index = matches[0].0;
            let ty = |ty: &crate::ast::Type| {
                let mut out = String::new();
                crate::format::write_type(&mut out, ty);
                out
            };
            let mut bindings = f
                .params
                .iter()
                .map(|p| json!({"name":p.name,"type":ty(&p.ty)}))
                .collect::<Vec<_>>();
            if post {
                bindings.push(json!({"name":"result","type":ty(&f.return_type)}));
            }
            let guards = f
                .requires
                .iter()
                .take(if post { f.requires.len() } else { index })
                .map(|e| crate::format::expr(e, 0))
                .collect::<Vec<_>>();
            answer = Some(
                json!({"owner":id,"clause":clause,"index":index,"predicate":predicate,
                "bindings":bindings,"guards":guards,"prior_facts":guards,
                "implementation":{"path":src.path(),"line":f.body.span.line,"column":f.body.span.column}}),
            );
        }
    }
    Ok(answer.unwrap_or(Value::Null))
}

impl StrictSnapshot {
    pub fn require_current(
        &self,
        revision: &ProjectRevision,
        laws: &LawSet,
        policy: &super::strict::StrictLawPolicy,
    ) -> Result<()> {
        if self.revision != revision.project_revision()
            || self.laws_digest != laws.digest()
            || self.policy != policy.digest()
        {
            return Err(super::drift("retained candidate or policy changed"));
        }
        Ok(())
    }
}

/// This secondary explanation never changes the independently replayed
/// inventory. An abstract model does not become a concrete counterexample.
impl StrictSnapshot {
    pub fn guarded_call_detail(
        &self,
        revision: &ProjectRevision,
        laws: &LawSet,
        expected: &str,
        law: &str,
        solver: &crate::assurance_manifest::smt_discharge::Provisioning,
        limits: &crate::assurance_manifest::smt_discharge::RunLimits,
        max_bytes: usize,
    ) -> Result<String> {
        let detail = self.expand(revision, laws, expected, law, max_bytes)?;
        let mut view: Value =
            serde_json::from_str(&detail).map_err(|_| invalid("invalid expansion"))?;
        let goal = &view["goal"];
        if goal["clause"] != "postcondition" || view["row"]["satisfied"] != false {
            return Err(invalid("expected one open source postcondition"));
        }
        let owner = goal["owner"]
            .as_str()
            .ok_or_else(|| invalid("missing guarded caller"))?;
        let failure = crate::assurance_manifest::modular_law::certificate::first_guarded_failure(
            revision, owner, solver, limits,
        )
        .map_err(|_| invalid("guarded profile refused this subject"))?;
        view["schema"] = json!("semaprax.guarded-law-detail.v1");
        view["first_function_failure"] = failure;
        bounded(&view, max_bytes)
    }
}

mod delivery;
