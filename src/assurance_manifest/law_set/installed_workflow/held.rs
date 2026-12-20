//! Restart by exact re-check. A handle never supplies a proof or grants consent.
use super::super::{drift, invalid, wire};
use super::{
    check_with_snapshot, strict, workflow, InstalledProofTool, LawSet, ProjectRevision, Request,
    Result, View,
};
use crate::diagnostic::Diagnostic;
use serde_json::{json, Value};
use std::collections::BTreeMap;

struct Witness {
    token: String,
    failure: String,
    values: BTreeMap<String, Value>,
}

pub struct HeldCheck {
    snapshot: workflow::StrictSnapshot,
    checkpoint: String,
    law: String,
    witness: Option<Witness>,
}
impl HeldCheck {
    /// Only a local host can set show_witness_values. Retain at most the model
    /// that passed the installed evaluator's checked replay and envelope cap.
    pub fn capture(
        revision: &ProjectRevision,
        laws: &LawSet,
        policy: &strict::StrictLawPolicy,
        tool: &InstalledProofTool,
        request: &Request<'_>,
        resume: Option<&str>,
    ) -> Result<Self> {
        let goal = request
            .source_goal
            .ok_or_else(|| invalid("missing selected goal"))?;
        if !matches!(request.view, View::Detail)
            || request.expected_candidate_revision != Some(revision.project_revision())
        {
            return Err(drift("explicit current revision and detail view required"));
        }
        let (reply, snapshot) = check_with_snapshot(revision, laws, policy, tool, request)?;
        let checkpoint = wire::digest(
            b"semaprax.law-restart.v1\0",
            &wire::canonical(&json!([
                env!("CARGO_PKG_VERSION"),
                snapshot.id(),
                revision.project_revision(),
                laws.digest(),
                policy.digest(),
                request.law_id,
                goal.path,
                goal.declaration,
                goal.ensures_index,
                tool.expected_version(),
                tool.proof_cache_options(),
                tool.proof_cache_executable_digest()
            ]))?,
        );
        if resume.is_some_and(|expected| expected != checkpoint) {
            return Err(drift("rechecked goal differs from checkpoint"));
        }
        let mut witness = None;
        if request.show_witness_values {
            let doc: Value = serde_json::from_str(&reply.document)
                .map_err(|_| invalid("invalid held document"))?;
            let attempt = &doc["proof_attempt"];
            let model = &attempt["counterexample"];
            if attempt["outcome"] == "disproved_concrete"
                && model["validated"] == true
                && model["replay"] == "checked_source"
                && model["redacted"] == false
            {
                let token = wire::digest(
                    b"semaprax.law-model.v1\0",
                    &wire::canonical(&json!([checkpoint, model]))?,
                );
                witness = Some(Witness {
                    token,
                    failure: model["failure"]
                        .as_str()
                        .ok_or_else(|| invalid("missing failure"))?
                        .to_owned(),
                    values: serde_json::from_value(model["values"].clone())
                        .map_err(|_| invalid("missing model"))?,
                });
            }
        }
        Ok(Self {
            snapshot,
            checkpoint,
            law: request.law_id.to_owned(),
            witness,
        })
    }
    pub fn snapshot(&self) -> &workflow::StrictSnapshot {
        &self.snapshot
    }
    pub fn checkpoint(&self) -> &str {
        &self.checkpoint
    }
    pub fn receipt(
        &self,
        revision: &ProjectRevision,
        laws: &LawSet,
        max_bytes: usize,
    ) -> Result<String> {
        let mut doc: Value = serde_json::from_str(&self.snapshot.expand(
            revision,
            laws,
            self.snapshot.id(),
            &self.law,
            max_bytes,
        )?)
        .map_err(|_| invalid("invalid expansion"))?;
        doc["schema"] = json!("semaprax.held-check.v1");
        doc["checkpoint"] = json!(self.checkpoint);
        if let Some(w) = &self.witness {
            doc["witness"] = json!({"token":w.token,"count":w.values.len(),"failure":w.failure});
        }
        workflow::bounded(&doc, max_bytes)
    }
    /// For an immutable held check. Live hosts additionally call require_current.
    pub fn witness_page(
        &self,
        current: &str,
        law: &str,
        token: &str,
        offset: usize,
        limit: usize,
        max_bytes: usize,
    ) -> Result<String> {
        let w = self
            .witness
            .as_ref()
            .filter(|w| self.law == law && current == self.snapshot.id() && w.token == token)
            .ok_or_else(|| drift("no matching held witness"))?;
        let total = w.values.len();
        if !(1..=64).contains(&limit) || (offset != 0 && offset >= total) {
            return Err(vec![Diagnostic::io("SPX-LW130", "invalid witness page")]);
        }
        let rows: Vec<_> = w.values.iter().skip(offset).take(limit).collect();
        let end = offset + rows.len();
        workflow::bounded(
            &json!({"schema":"semaprax.held-witness.v1","current":current,"law":law,
            "token":token,"failure":w.failure,"total":total,"offset":offset,"rows":rows,
            "next_offset":(end<total).then_some(end),"omitted":total-rows.len(),
            "source_authority":false,"publication_authority":false}),
            max_bytes,
        )
    }
}
