//! Versioned, read-only summary proof transcript with live solver replay.
//!
//! The JSON envelope is evidence, never authority. Independent acceptance
//! rederives the current linked Project plan and reruns each checked query.
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};

use crate::assurance_manifest::smt_discharge::{self as smt, Provisioning, RunLimits};
use crate::project::ProjectRevision;
use crate::proof_export::installed::InstalledProofTool;

use super::{
    plan,
    summary::{prove_straight_line, ModularFailure, ModularProof},
    Refusal,
};

pub const SCHEMA: &str = "semaprax.modular-scalar-summary-proof.v2";
const MAX_CERTIFICATE_BYTES: usize = 262_144;
const DOMAIN: &[u8] = b"semaprax.modular-scalar-summary-proof.payload.v2\0";

#[derive(Clone, Debug)]
pub enum ReplayFailure {
    Refused(Refusal),
    Proof(ModularFailure),
    Malformed,
    Capacity,
    Stale,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Drift {
    Exact,
    UnrelatedRevision,
    DependencyChanged,
}

fn digest(payload: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(DOMAIN);
    hash.update(payload.as_bytes());
    format!("sha256:{:x}", crate::digest_hex::LowerHex(hash.finalize()))
}

fn summary_rows(proof: &ModularProof) -> Value {
    Value::Array(
        proof
            .plan
            .summaries
            .iter()
            .map(|row| {
                json!({
                    "declaration_id":row.declaration_id,
                    "local_digest":row.local_digest,
                    "digest":row.digest,
                    "calls":row.calls.iter().map(|call| json!({
                        "expression_id":call.expression_id,"callee":call.callee
                    })).collect::<Vec<_>>(),
                    "dependencies":row.dependencies.iter().map(|dependency| json!({
                        "callee":dependency.callee,"digest":dependency.digest
                    })).collect::<Vec<_>>()
                })
            })
            .collect(),
    )
}

fn payload(proof: &ModularProof, identity: &str, version: &str, boundary: &str) -> Value {
    json!({
        "profile":proof.plan.profile,
        "project_revision":proof.plan.project_revision,
        "target":proof.plan.target,
        "summaries":summary_rows(proof),
        "callee_clauses":proof.checked_callee_clauses.iter().map(|clause| json!({
            "declaration_id":clause.declaration_id,
            "obligation_id":clause.obligation_id,
            "summary_digest":clause.summary_digest,
            "ensures_index":clause.ensures_index,
            "script_digest":clause.script_digest,
            "solver_identity":clause.solver_identity,
            "solver_version":clause.solver_version
        })).collect::<Vec<_>>(),
        "caller_precondition_queries":proof.caller_precondition_obligation_ids.iter().zip(&proof.caller_precondition_scripts).map(|(obligation_id,script_digest)| json!({"obligation_id":obligation_id,"script_digest":script_digest})).collect::<Vec<_>>(),
        "caller_postcondition_queries":proof.caller_postcondition_obligation_ids.iter().zip(&proof.caller_postcondition_scripts).map(|(obligation_id,script_digest)| json!({"obligation_id":obligation_id,"script_digest":script_digest})).collect::<Vec<_>>(),
        "toolchain":{"identity":identity,"version":version},
        "trusted_boundary":boundary,
        "publication_authority":false,
        "runtime_guard_removal":false
    })
}

fn envelope(
    proof: &ModularProof,
    identity: &str,
    version: &str,
    boundary: &str,
) -> Result<String, ReplayFailure> {
    let payload = payload(proof, identity, version, boundary);
    encode_payload(payload)
}

fn encode_payload(payload: Value) -> Result<String, ReplayFailure> {
    let canonical_payload =
        serde_json::to_string(&payload).map_err(|_| ReplayFailure::Malformed)?;
    let mut document = serde_json::to_string(&json!({
        "schema":SCHEMA,"payload":payload,"payload_digest":digest(&canonical_payload)
    }))
    .map_err(|_| ReplayFailure::Malformed)?;
    document.push('\n');
    if document.len() > MAX_CERTIFICATE_BYTES {
        return Err(ReplayFailure::Capacity);
    }
    Ok(document)
}

fn decode(document: &str) -> Result<Value, ReplayFailure> {
    if document.len() > MAX_CERTIFICATE_BYTES {
        return Err(ReplayFailure::Capacity);
    }
    let value: Value = serde_json::from_str(document).map_err(|_| ReplayFailure::Malformed)?;
    if value["schema"] != SCHEMA {
        return Err(ReplayFailure::Malformed);
    }
    let payload = value.get("payload").ok_or(ReplayFailure::Malformed)?;
    let encoded = serde_json::to_string(payload).map_err(|_| ReplayFailure::Malformed)?;
    let expected_digest = digest(&encoded);
    if value["payload_digest"].as_str() != Some(expected_digest.as_str()) {
        return Err(ReplayFailure::Malformed);
    }
    let mut canonical = serde_json::to_string(&value).map_err(|_| ReplayFailure::Malformed)?;
    canonical.push('\n');
    if canonical != document {
        return Err(ReplayFailure::Malformed);
    }
    Ok(value)
}

/// Advisory drift classification. It does not validate proof claims and must
/// not attach evidence; use `replay` for a result eligible for consideration.
pub fn classify_drift(
    document: &str,
    revision: &ProjectRevision,
    target: &str,
) -> Result<Drift, ReplayFailure> {
    let value = decode(document)?;
    let payload = &value["payload"];
    if payload["target"] != target {
        return Ok(Drift::DependencyChanged);
    }
    let current = plan(revision, target).map_err(ReplayFailure::Refused)?;
    let old = payload["summaries"]
        .as_array()
        .ok_or(ReplayFailure::Malformed)?;
    if old.len() != current.summaries.len()
        || old.iter().zip(&current.summaries).any(|(record, row)| {
            record["declaration_id"] != row.declaration_id || record["digest"] != row.digest
        })
    {
        return Ok(Drift::DependencyChanged);
    }
    if payload["project_revision"] == revision.project_revision() {
        Ok(Drift::Exact)
    } else {
        Ok(Drift::UnrelatedRevision)
    }
}

/// Export after real solver discharge under exact authenticated Project data.
pub fn export(
    revision: &ProjectRevision,
    target: &str,
    provisioning: &Provisioning,
    limits: &RunLimits,
) -> Result<String, ReplayFailure> {
    let proof = prove_straight_line(revision, target, Some(provisioning), limits)
        .map_err(ReplayFailure::Proof)?;
    let version = smt::solver_version(provisioning).ok_or(ReplayFailure::Malformed)?;
    envelope(
        &proof,
        provisioning.identity,
        &version,
        "trusted_local_explicit_z3",
    )
}

/// Independently rerun all callee, precondition and caller queries, then
/// compare every versioned byte. Unknown, drift, missing solver or SAT refuse.
pub fn replay(
    document: &str,
    revision: &ProjectRevision,
    target: &str,
    provisioning: &Provisioning,
    limits: &RunLimits,
) -> Result<ModularProof, ReplayFailure> {
    decode(document)?;
    let proof = prove_straight_line(revision, target, Some(provisioning), limits)
        .map_err(ReplayFailure::Proof)?;
    let version = smt::solver_version(provisioning).ok_or(ReplayFailure::Malformed)?;
    if envelope(
        &proof,
        provisioning.identity,
        &version,
        "trusted_local_explicit_z3",
    )? != document
    {
        return Err(ReplayFailure::Stale);
    }
    Ok(proof)
}

/// Export only after all queries pass through the held installed tool.
pub fn export_installed(
    revision: &ProjectRevision,
    target: &str,
    tool: &InstalledProofTool,
) -> Result<String, ReplayFailure> {
    let proof = super::installed::prove_straight_line_installed(revision, target, tool)
        .map_err(ReplayFailure::Proof)?;
    encode_installed(&proof, tool)
}

pub(crate) fn encode_installed(
    proof: &ModularProof,
    tool: &InstalledProofTool,
) -> Result<String, ReplayFailure> {
    envelope(
        proof,
        "z3",
        tool.expected_version(),
        "trusted_local_registered_z3",
    )
}

/// Independent registered-tool replay before any Project attachment.
pub fn replay_installed(
    document: &str,
    revision: &ProjectRevision,
    target: &str,
    tool: &InstalledProofTool,
) -> Result<ModularProof, ReplayFailure> {
    decode(document)?;
    let proof = super::installed::prove_straight_line_installed(revision, target, tool)
        .map_err(ReplayFailure::Proof)?;
    if envelope(
        &proof,
        "z3",
        tool.expected_version(),
        "trusted_local_registered_z3",
    )? != document
    {
        return Err(ReplayFailure::Stale);
    }
    Ok(proof)
}

/// Opt-in guarded summary profile. Reuse the complete v2 transcript format,
/// with a distinct plan profile and boundary. No fallback from straight-line.
fn guarded(
    revision: &ProjectRevision,
    target: &str,
    provisioning: &Provisioning,
    limits: &RunLimits,
) -> Result<(String, ModularProof), ReplayFailure> {
    let prepared =
        super::summary::prepare_profile(revision, target, true).map_err(ReplayFailure::Refused)?;
    let mut inventory = prepared
        .guard_inventory(u64::try_from(limits.timeout.as_millis()).unwrap_or(u64::MAX))
        .map_err(ReplayFailure::Refused)?;
    inventory["timeout_ns"] = json!(limits.timeout.as_nanos().to_string());
    inventory["max_output_bytes"] = json!(limits.max_output_bytes);
    let proof = super::summary::prove_prepared(prepared, |_, query| {
        Ok(smt::discharge_postcondition(
            &query.function,
            query.index,
            Some(provisioning),
            limits,
        ))
    })
    .map_err(ReplayFailure::Proof)?;
    let version = smt::solver_version(provisioning).ok_or(ReplayFailure::Malformed)?;
    let mut contents = payload(
        &proof,
        provisioning.identity,
        &version,
        "trusted_local_explicit_z3_guarded_v1",
    );
    contents["guarded"] = inventory;
    Ok((encode_payload(contents)?, proof))
}

pub fn export_guarded(
    revision: &ProjectRevision,
    target: &str,
    provisioning: &Provisioning,
    limits: &RunLimits,
) -> Result<String, ReplayFailure> {
    guarded(revision, target, provisioning, limits).map(|(document, _)| document)
}

pub fn replay_guarded(
    document: &str,
    revision: &ProjectRevision,
    target: &str,
    provisioning: &Provisioning,
    limits: &RunLimits,
) -> Result<ModularProof, ReplayFailure> {
    let value = decode(document)?;
    if value["payload"]["profile"] != "semaprax.modular-scalar-guarded.v1"
        || value["payload"]["project_revision"] != revision.project_revision()
        || value["payload"]["target"] != target
    {
        return Err(ReplayFailure::Stale);
    }
    let (fresh, proof) = guarded(revision, target, provisioning, limits)?;
    if document != fresh {
        return Err(ReplayFailure::Stale);
    }
    Ok(proof)
}

/// Rerun the same checked queries without producing a certificate. Only the
/// first unproved query is returned. A summary model is never a caller witness.
pub(crate) fn first_guarded_failure(
    revision: &ProjectRevision,
    target: &str,
    provisioning: &Provisioning,
    limits: &RunLimits,
) -> Result<Value, Refusal> {
    use super::summary::{prepare_profile, prove_prepared, QueryKind};
    let prepared = prepare_profile(revision, target, true)?;
    let inventory =
        prepared.guard_inventory(u64::try_from(limits.timeout.as_millis()).unwrap_or(u64::MAX))?;
    let mut failure = Value::Null;
    let result = prove_prepared(prepared, |kind, query| {
        let outcome =
            smt::discharge_postcondition(&query.function, query.index, Some(provisioning), limits);
        let disposition = match &outcome {
            smt::DischargeOutcome::Proved { .. } => return Ok(outcome),
            smt::DischargeOutcome::Refuted { .. } => "abstract_counterexample",
            smt::DischargeOutcome::Inconclusive { .. } => "inconclusive",
        };
        let stage = match kind {
            QueryKind::Callee => "callee",
            QueryKind::Precondition => "call",
            QueryKind::Caller => "postcondition",
        };
        let path = inventory["paths"].as_array().and_then(|paths| {
            paths.iter().find(|p| {
                p["obligations"].as_array().is_some_and(|ids| {
                    ids.iter()
                        .any(|id| id.as_str() == Some(query.obligation_id.as_str()))
                })
            })
        });
        failure = json!({"stage":stage,"disposition":disposition,"path":path,"owner":query.declaration_id,"obligation":query.obligation_id});
        Ok(outcome)
    });
    if result.is_err() && failure.is_null() {
        return Err(Refusal::UnsupportedExpr {
            owner: target.into(),
        });
    }
    Ok(failure)
}
