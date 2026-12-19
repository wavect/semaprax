//! Compact delivery of all verdicts, including explicit erasure on replacement.
use super::{bounded, json, StrictSnapshot, Value, MAX_VIEW_BYTES};
use crate::assurance_manifest::law_set::{drift, Result};
use crate::diagnostic::Diagnostic;

impl StrictSnapshot {
    fn verdicts(&self, prior: Option<&Self>) -> Value {
        let mut out = serde_json::Map::new();
        for (id, row) in &self.rows {
            if prior.and_then(|b| b.rows.get(id)) == Some(row) {
                continue;
            }
            out.insert(
                id.clone(),
                json!([
                    row["satisfied"],
                    row["failure"],
                    row["obligation_id"],
                    row["attempt"]
                ]),
            );
        }
        Value::Object(out)
    }

    /// Establish a complete base before following adaptive updates.
    pub fn full_verdicts(&self, expected: &str, max_bytes: usize) -> Result<String> {
        if self.id != expected {
            return Err(drift("wrong verdict snapshot"));
        }
        bounded(
            &json!({"schema":"semaprax.strict-verdicts.v1","mode":"replace",
            "current":self.id,"candidate_revision":self.revision,"policy_digest":self.policy,
            "accepted":self.accepted,"counts":self.counts,"rows":self.verdicts(None),
            "omitted":0,"source_authority":false,"publication_authority":false}),
            max_bytes,
        )
    }

    /// Choose by complete encoded length, with a complete replacement on ties.
    /// No loss of information is allowed to meet the cap.
    pub fn update_from(
        &self,
        base: &Self,
        expected_base: &str,
        expected_current: &str,
        max_bytes: usize,
    ) -> Result<String> {
        if base.id != expected_base || self.id != expected_current || self.policy != base.policy {
            return Err(drift("law update snapshot or policy changed"));
        }
        if !(256..=MAX_VIEW_BYTES).contains(&max_bytes) {
            return Err(budget());
        }
        let mut frame = json!({"schema":"semaprax.strict-verdicts.v1","mode":"replace",
            "base":base.id,"base_revision":base.revision,"current":self.id,
            "candidate_revision":self.revision,"policy_digest":self.policy,
            "accepted":self.accepted,"counts":self.counts,
            "omitted":0,"source_authority":false,"publication_authority":false});
        frame["rows"] = self.verdicts(None);
        let full = bounded(&frame, max_bytes);
        frame["mode"] = json!("patch");
        frame["rows"] = self.verdicts(Some(base));
        frame["removed"] = json!(base
            .rows
            .keys()
            .filter(|id| !self.rows.contains_key(*id))
            .collect::<Vec<_>>());
        let delta = bounded(&frame, max_bytes);
        match (full, delta) {
            (Ok(a), Ok(b)) => Ok(if a.len() <= b.len() { a } else { b }),
            (Ok(doc), Err(_)) | (Err(_), Ok(doc)) => Ok(doc),
            _ => Err(budget()),
        }
    }
}

fn budget() -> Vec<Diagnostic> {
    vec![Diagnostic::io(
        "SPX-LW130",
        "complete verdict update exceeds the allowed budget; use paged changes_from",
    )]
}
