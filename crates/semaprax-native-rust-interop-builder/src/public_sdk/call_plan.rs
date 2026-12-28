//! Read-only projections share descriptor replay. Only a call plan requests
//! crossing counts from the same verified closure that produced its descriptor.
use super::{project::ProjectSdkSubject, *};
use serde_json::json;

pub(super) type Prepare<P, T> =
    fn(&P, &[u8]) -> Result<(crate::implementation::PreparedNativeRustInterop, T), Vec<Diagnostic>>;

pub(super) struct PreviewFacts {
    pub descriptor: DescriptorFacts,
    pub digest: String,
    pub capabilities: Vec<String>,
}

fn arguments(parameters: &[Parameter]) -> Vec<Value> {
    parameters
        .iter()
        .enumerate()
        .map(|(index, param)| {
            json!({"rust": format!("arg_{index}"), "source": param.name, "type": param.ty.wire()})
        })
        .collect()
}

impl PreviewFacts {
    pub(super) fn call_plan(
        self,
        counts: [u16; MAX_EXPORTS],
        project: Option<&ProjectSdkSubject>,
    ) -> Result<String, Vec<Diagnostic>> {
        const LIMIT: u16 = crate::implementation::MAX_CALLS_PER_BRIDGE as u16;
        let facts = self.descriptor;
        let mut exports = Vec::with_capacity(facts.exports.len());
        // Descriptor replay checks every selected ID in canonical selection
        // order. Never silently omit a selected export or claim zero cost.
        for (index, export) in facts.exports.iter().enumerate() {
            let upper = match counts.get(index).copied() {
                Some(n @ 1..=LIMIT) => Some(n),
                Some(n) if n == LIMIT + 1 => None,
                _ => return Err(vec![sdk_error("Native Rust SDK call plan replay failed")]),
            };
            exports.push(json!({
                "id": export.id, "parameters": arguments(&export.parameters),
                "result": export.result.wire(), "crossings_upper": upper,
            }));
        }
        let imports: Vec<_> = facts
            .imports
            .iter()
            .map(|import| {
                json!({
                    "id": import.id, "parameters": arguments(&import.parameters),
                    "result": import.result.wire(), "failure_domain": import.failure_domain,
                })
            })
            .collect();
        let mut plan = json!({
            "schema": "semaprax.native-rust-sdk-call-plan.v1",
            "descriptor_digest": self.digest, "module": facts.module, "target_triple": facts.target,
            "capabilities": self.capabilities, "crossing_limit": LIMIT,
            "exports": exports, "imports": imports,
        });
        if let Some(subject) = project {
            plan["project_revision"] = json!(subject.project_revision);
            plan["workspace_revision"] = json!(subject.workspace_revision);
            plan["subject_digest"] = json!(subject.digest);
        } else {
            plan["source_revision"] = json!(facts.source_revision);
        }
        Ok(plan.to_string())
    }
}
