//! Bounded provider-neutral email delivery and authority-free envelope replay.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use sha2::{Digest as _, Sha256};

use super::ledger::delivery_session::{
    DeliverySessionCheckpoint, DeliverySessionCheckpointRefusal, DeliverySessionCheckpointStore,
    DeliverySessionCommitment, TypedDeliveryCheckpointStore,
};
use super::*;

pub const MAX_EMAIL_RECIPIENTS: usize = 64;
pub const MAX_EMAIL_SUBJECT_BYTES: usize = 256;
pub const MAX_EMAIL_BODY_BYTES: usize = 8_192;
pub const MAX_EMAIL_ATTACHMENTS: usize = 4;
pub const MAX_EMAIL_ATTACHMENT_NAME_BYTES: usize = 128;
pub const MAX_EMAIL_ATTACHMENT_BYTES: usize = 2_048;

/// One opaque attachment supplied to the provider-neutral email envelope.
/// Attachment bytes do not appear in debug output or delivery evidence.
pub struct EmailAttachment {
    pub name: String,
    pub media_type: String,
    pub body: Vec<u8>,
}

impl fmt::Debug for EmailAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EmailAttachment")
            .field("name", &"[REDACTED]")
            .field("media_type", &self.media_type)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

/// Caller-selected email data for one deployment-selected provider adapter.
/// This is not SMTP and grants no DNS, socket, or credential authority.
pub struct EmailRequest {
    pub endpoint: String,
    pub delivery_id: String,
    pub idempotency_key: String,
    pub sender: String,
    pub recipients: Vec<String>,
    pub reply_to: Option<String>,
    pub subject: String,
    pub body: Vec<u8>,
    pub attachments: Vec<EmailAttachment>,
    pub deadline_ms: u64,
}

impl fmt::Debug for EmailRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EmailRequest")
            .field("endpoint_origin", &canonical_origin(&self.endpoint))
            .field("delivery_id", &"[REDACTED]")
            .field("idempotency_key", &"[REDACTED]")
            .field("sender", &"[REDACTED]")
            .field("recipient_count", &self.recipients.len())
            .field("has_reply_to", &self.reply_to.is_some())
            .field("subject", &"[REDACTED]")
            .field("body_bytes", &self.body.len())
            .field("attachment_count", &self.attachments.len())
            .field("deadline_ms", &self.deadline_ms)
            .finish()
    }
}

impl EmailRequest {
    fn encode(&self, limit: usize) -> Result<Vec<u8>, Refusal> {
        let attachments = self
            .attachments
            .iter()
            .map(|attachment| {
                serde_json::json!({
                    "body_hex": crate::digest_hex::encode_bytes(&attachment.body),
                    "media_type": attachment.media_type,
                    "name": attachment.name,
                })
            })
            .collect::<Vec<_>>();
        let value = serde_json::json!({
            "attachments": attachments,
            "body_hex": crate::digest_hex::encode_bytes(&self.body),
            "recipients": self.recipients,
            "reply_to": self.reply_to,
            "schema": "semaprax.outbound.email-request.v1",
            "sender": self.sender,
            "subject": self.subject,
        });
        let mut output = CappedJsonWriter::new(limit);
        serde_json::to_writer(&mut output, &value).map_err(|_| Refusal::RequestTooLarge)?;
        Ok(output.finish())
    }
}

/// Refusal while independently decoding a provider-neutral email envelope.
/// This diagnostic result cannot create delivery authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmailEnvelopeMismatch {
    Malformed,
    NonCanonical,
    Schema,
    Bound,
    PreparedRequest,
}

/// An admitted email request that has not reached an adapter. It owns the
/// single-use capability until the session either dispatches or exactly
/// replays the host-owned ledger result.
pub struct PreparedEmailDelivery {
    capability: OutboundCapability,
    origin: String,
    delivery_id: String,
    idempotency_key: String,
    identity: DeliveryIdentity,
    session_identity_digest: String,
    policy_digest: String,
    request: PreparedRequest,
}

impl fmt::Debug for PreparedEmailDelivery {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedEmailDelivery")
            .field("origin", &self.origin)
            .field("request", &self.request)
            .field("bindings", &"[REDACTED]")
            .finish()
    }
}

/// A disposition-only result from a host-owned email reconciliation session.
/// It intentionally has no provider response body: the session drops even a
/// bounded accepted body before committing local replay state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmailDeliveryReceipt {
    evidence: DeliveryEvidence,
    replayed: bool,
}

impl EmailDeliveryReceipt {
    pub fn evidence(&self) -> &DeliveryEvidence {
        &self.evidence
    }

    pub fn was_replayed(&self) -> bool {
        self.replayed
    }
}

/// Refusal from the additive host-owned, disposition-only email session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmailLedgerRefusal {
    Ledger(LedgerRefusal),
    PolicyChanged,
    ReplayBindingUnavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmailDeliverySessionCheckpoint {
    inner: DeliverySessionCheckpoint,
}

impl EmailDeliverySessionCheckpoint {
    pub fn render(&self) -> String {
        self.inner.render()
    }
    pub fn digest(&self) -> String {
        self.inner.digest()
    }
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }
}

pub trait EmailDeliverySessionCheckpointStore {
    fn commit(&mut self, checkpoint: &EmailDeliverySessionCheckpoint) -> CheckpointCommit;
}

pub struct EmailDeliverySessionRestoreCapability {
    expected_digest: String,
    expected_capacity: usize,
}

impl EmailDeliverySessionRestoreCapability {
    pub fn grant_for_trusted_host(
        expected_digest: impl Into<String>,
        expected_capacity: usize,
    ) -> Result<Self, EmailDeliverySessionRestoreRefusal> {
        let expected_digest = expected_digest.into();
        if !valid_sha256(&expected_digest)
            || expected_capacity == 0
            || expected_capacity > MAX_LEDGER_ENTRIES
        {
            return Err(EmailDeliverySessionRestoreRefusal::InvalidCapability);
        }
        Ok(Self {
            expected_digest,
            expected_capacity,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmailDeliverySessionRestoreRefusal {
    InvalidCapability,
    Checkpoint(DeliverySessionCheckpointRefusal),
    CapacityMismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DurableEmailDeliveryOutcome {
    Dispatched(EmailDeliveryReceipt),
    Replayed(EmailDeliveryReceipt),
    IntentNotCommitted,
    IntentUncertain(EmailDeliveryReceipt),
    SettlementUncertain(EmailDeliveryReceipt),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DurableEmailLedgerRefusal {
    Session(EmailLedgerRefusal),
    Durable(DurableLedgerRefusal),
}

impl From<LedgerRefusal> for EmailLedgerRefusal {
    fn from(value: LedgerRefusal) -> Self {
        Self::Ledger(value)
    }
}

/// Process-local integration of [`HostDeliveryLedger`] at the provider-neutral
/// email boundary. Only SHA-256 commitments are retained alongside the ledger;
/// no request, identity, credential, or provider response bytes are stored.
pub struct EmailDeliverySession {
    ledger: HostDeliveryLedger,
    policy_commitments: BTreeMap<String, DeliverySessionCommitment>,
}

impl EmailDeliverySession {
    pub fn new(capacity: usize) -> Result<Self, EmailLedgerRefusal> {
        Ok(Self {
            ledger: HostDeliveryLedger::new(capacity)?,
            policy_commitments: BTreeMap::new(),
        })
    }

    pub fn len(&self) -> usize {
        self.ledger.len()
    }

    /// Export disposition observations only, excluding session policy bindings.
    /// An imported checkpoint is read-only and cannot restore this session.
    pub fn checkpoint(&self) -> Result<LedgerCheckpoint, LedgerCheckpointRefusal> {
        self.ledger.checkpoint()
    }

    pub fn session_checkpoint(
        &self,
    ) -> Result<EmailDeliverySessionCheckpoint, DeliverySessionCheckpointRefusal> {
        Ok(EmailDeliverySessionCheckpoint {
            inner: DeliverySessionCheckpoint::from_session(
                "email",
                &self.ledger,
                &self.policy_commitments,
            )?,
        })
    }

    pub fn restore_authenticated(
        bytes: &[u8],
        capability: EmailDeliverySessionRestoreCapability,
    ) -> Result<Self, EmailDeliverySessionRestoreRefusal> {
        let checkpoint =
            DeliverySessionCheckpoint::decode(bytes, &capability.expected_digest, "email")
                .map_err(EmailDeliverySessionRestoreRefusal::Checkpoint)?;
        if checkpoint.capacity() != capability.expected_capacity {
            return Err(EmailDeliverySessionRestoreRefusal::CapacityMismatch);
        }
        let (ledger, policy_commitments) = checkpoint
            .restore()
            .map_err(EmailDeliverySessionRestoreRefusal::Checkpoint)?;
        Ok(Self {
            ledger,
            policy_commitments,
        })
    }

    pub fn verify_checkpoint(
        &self,
        checkpoint: &LedgerCheckpoint,
    ) -> Result<(), LedgerCheckpointRefusal> {
        checkpoint.verify_against(&self.ledger)
    }

    /// Reconcile one prepared email request before adapter dispatch.
    ///
    /// A matching replay never enters `adapter.send`. This mode settles only
    /// the closed disposition, so nonempty provider response bytes are dropped
    /// on the original attempt and are not required to reconstruct a replay.
    /// A panic after adapter entry leaves the pre-dispatch policy commitment
    /// and underlying ledger's provisional uncertainty intact, making that
    /// uncertainty replayable without another adapter call.
    pub fn reconcile(
        &mut self,
        prepared: PreparedEmailDelivery,
        adapter: &mut impl OutboundAdapter,
    ) -> Result<EmailDeliveryReceipt, EmailLedgerRefusal> {
        if let Some(existing) = self
            .policy_commitments
            .get(&prepared.session_identity_digest)
        {
            if existing.policy != prepared.policy_digest {
                return Err(EmailLedgerRefusal::PolicyChanged);
            }
        }

        let inserted_commitment = if self
            .policy_commitments
            .contains_key(&prepared.session_identity_digest)
        {
            false
        } else {
            self.policy_commitments.insert(
                prepared.session_identity_digest.clone(),
                DeliverySessionCommitment {
                    policy: prepared.policy_digest.clone(),
                    request: request_digest(&prepared.request),
                },
            );
            true
        };
        let outcome =
            match self
                .ledger
                .reconcile(prepared.identity.clone(), &prepared.request, |request| {
                    let observation = adapter.send(request);
                    settlement_disposition(request, &observation)
                }) {
                Ok(outcome) => outcome,
                Err(refusal) => {
                    if inserted_commitment {
                        self.policy_commitments
                            .remove(&prepared.session_identity_digest);
                    }
                    return Err(refusal.into());
                }
            };
        let replayed = !outcome.was_dispatched();
        if replayed
            && !self
                .policy_commitments
                .contains_key(&prepared.session_identity_digest)
        {
            return Err(EmailLedgerRefusal::ReplayBindingUnavailable);
        }
        let disposition = outcome.record().disposition().clone();
        Ok(EmailDeliveryReceipt {
            evidence: delivery_evidence(
                prepared.capability,
                prepared.origin,
                prepared.delivery_id,
                prepared.idempotency_key,
                prepared.request,
                disposition,
            ),
            replayed,
        })
    }

    pub fn reconcile_durable(
        &mut self,
        prepared: PreparedEmailDelivery,
        store: &mut impl EmailDeliverySessionCheckpointStore,
        adapter: &mut impl OutboundAdapter,
    ) -> Result<DurableEmailDeliveryOutcome, DurableEmailLedgerRefusal> {
        if email_policy_digest(&prepared.capability.policy) != prepared.policy_digest {
            return Err(DurableEmailLedgerRefusal::Session(
                EmailLedgerRefusal::PolicyChanged,
            ));
        }
        if let Some(existing) = self
            .policy_commitments
            .get(&prepared.session_identity_digest)
        {
            if existing.policy != prepared.policy_digest {
                return Err(DurableEmailLedgerRefusal::Session(
                    EmailLedgerRefusal::PolicyChanged,
                ));
            }
        }
        let inserted = if self
            .policy_commitments
            .contains_key(&prepared.session_identity_digest)
        {
            false
        } else {
            self.policy_commitments.insert(
                prepared.session_identity_digest.clone(),
                DeliverySessionCommitment {
                    policy: prepared.policy_digest.clone(),
                    request: request_digest(&prepared.request),
                },
            );
            true
        };
        let mut wrapper = EmailTypedCheckpointStore { store };
        let mut typed_store = TypedDeliveryCheckpointStore {
            store: &mut wrapper,
            kind: "email",
            commitments: &self.policy_commitments,
        };
        let outcome = self.ledger.reconcile_durable(
            prepared.identity.clone(),
            &prepared.request,
            &mut typed_store,
            |request| settlement_disposition(request, &adapter.send(request)),
        );
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                if inserted {
                    self.policy_commitments
                        .remove(&prepared.session_identity_digest);
                }
                return Err(DurableEmailLedgerRefusal::Durable(error));
            }
        };
        if matches!(outcome, DurableLedgerOutcome::IntentNotCommitted) && inserted {
            self.policy_commitments
                .remove(&prepared.session_identity_digest);
        }
        Ok(match outcome {
            DurableLedgerOutcome::Dispatched(record) => DurableEmailDeliveryOutcome::Dispatched(
                durable_email_receipt(prepared, record, false),
            ),
            DurableLedgerOutcome::Replayed(record) => {
                DurableEmailDeliveryOutcome::Replayed(durable_email_receipt(prepared, record, true))
            }
            DurableLedgerOutcome::IntentNotCommitted => {
                DurableEmailDeliveryOutcome::IntentNotCommitted
            }
            DurableLedgerOutcome::IntentUncertain(record) => {
                DurableEmailDeliveryOutcome::IntentUncertain(durable_email_receipt(
                    prepared, record, false,
                ))
            }
            DurableLedgerOutcome::SettlementUncertain(record) => {
                DurableEmailDeliveryOutcome::SettlementUncertain(durable_email_receipt(
                    prepared, record, false,
                ))
            }
        })
    }
}

struct EmailTypedCheckpointStore<'a, Store> {
    store: &'a mut Store,
}

impl<Store: EmailDeliverySessionCheckpointStore> DeliverySessionCheckpointStore
    for EmailTypedCheckpointStore<'_, Store>
{
    fn commit(&mut self, checkpoint: &DeliverySessionCheckpoint) -> CheckpointCommit {
        self.store.commit(&EmailDeliverySessionCheckpoint {
            inner: checkpoint.clone(),
        })
    }
}

fn durable_email_receipt(
    prepared: PreparedEmailDelivery,
    record: LedgerRecord,
    replayed: bool,
) -> EmailDeliveryReceipt {
    EmailDeliveryReceipt {
        evidence: delivery_evidence(
            prepared.capability,
            prepared.origin,
            prepared.delivery_id,
            prepared.idempotency_key,
            prepared.request,
            record.disposition().clone(),
        ),
        replayed,
    }
}

/// Validate and construct the exact email request that a reconciliation
/// session may physically dispatch once. No adapter is called here.
pub fn prepare_email_delivery(
    capability: OutboundCapability,
    request: EmailRequest,
) -> Result<PreparedEmailDelivery, Refusal> {
    let origin = validate_email(&capability.policy, &request)?;
    let body = request.encode(capability.policy.max_request_bytes)?;
    let identity = DeliveryIdentity::new(
        capability.deployment_binding.clone(),
        capability.invocation_id.clone(),
        request.idempotency_key.clone(),
    )
    .map_err(|_| Refusal::InvalidIdentity)?;
    let session_identity_digest = email_session_identity_digest(
        &capability.deployment_binding,
        &capability.invocation_id,
        &request.idempotency_key,
    );
    let policy_digest = email_policy_digest(&capability.policy);
    let max_response_bytes = capability.policy.max_response_bytes;
    Ok(PreparedEmailDelivery {
        capability,
        origin,
        delivery_id: request.delivery_id.clone(),
        idempotency_key: request.idempotency_key.clone(),
        identity,
        session_identity_digest,
        policy_digest,
        request: PreparedRequest {
            method: HttpMethod::Post,
            endpoint: request.endpoint,
            headers: vec![
                (
                    "content-type".into(),
                    "application/vnd.semaprax.email.v1+json".into(),
                ),
                ("idempotency-key".into(), request.idempotency_key),
                ("x-semaprax-delivery-id".into(), request.delivery_id),
            ],
            body,
            deadline_ms: request.deadline_ms,
            max_redirects: 0,
            max_response_bytes,
        },
    })
}

/// Validate and attempt one provider-neutral email delivery.
pub fn deliver_email(
    capability: OutboundCapability,
    request: EmailRequest,
    adapter: &mut impl OutboundAdapter,
) -> Result<DeliveryResult, Refusal> {
    let origin = validate_email(&capability.policy, &request)?;
    let body = request.encode(capability.policy.max_request_bytes)?;
    let prepared = PreparedRequest {
        method: HttpMethod::Post,
        endpoint: request.endpoint,
        headers: vec![
            (
                "content-type".into(),
                "application/vnd.semaprax.email.v1+json".into(),
            ),
            ("idempotency-key".into(), request.idempotency_key.clone()),
            ("x-semaprax-delivery-id".into(), request.delivery_id.clone()),
        ],
        body,
        deadline_ms: request.deadline_ms,
        max_redirects: 0,
        max_response_bytes: capability.policy.max_response_bytes,
    };
    let observation = adapter.send(&prepared);
    Ok(settle(
        capability,
        origin,
        request.delivery_id,
        request.idempotency_key,
        prepared,
        observation,
    ))
}

fn email_session_identity_digest(
    deployment_binding: &str,
    invocation_id: &str,
    idempotency_key: &str,
) -> String {
    let mut hash = Sha256::new();
    hash.update(b"semaprax.outbound.email-session.identity.v1\0");
    for part in [
        deployment_binding.as_bytes(),
        invocation_id.as_bytes(),
        idempotency_key.as_bytes(),
    ] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    format!("sha256:{:x}", crate::digest_hex::LowerHex(hash.finalize()))
}

/// Bind the complete effective policy, rather than trusting the policy label
/// to be content-addressed by a host. `allowed_origins` is a `BTreeSet`, so its
/// canonical iteration order is part of this deterministic commitment.
fn email_policy_digest(policy: &OutboundPolicy) -> String {
    let mut hash = Sha256::new();
    hash.update(b"semaprax.outbound.email-session.policy.v1\0");
    digest_part(&mut hash, policy.policy_id.as_bytes());
    hash.update((policy.allowed_origins.len() as u64).to_le_bytes());
    for origin in &policy.allowed_origins {
        digest_part(&mut hash, origin.as_bytes());
    }
    hash.update((policy.max_request_bytes as u64).to_le_bytes());
    hash.update((policy.max_response_bytes as u64).to_le_bytes());
    hash.update(policy.max_deadline_ms.to_le_bytes());
    hash.update((policy.max_export_fields as u64).to_le_bytes());
    hash.update((policy.max_export_labels as u64).to_le_bytes());
    format!("sha256:{:x}", crate::digest_hex::LowerHex(hash.finalize()))
}

/// Strictly decode a canonical email envelope and bind it to one prepared
/// request. This replay observes no capability, credentials, or adapter.
pub fn verify_email_envelope(
    bytes: &[u8],
    expected_request: &PreparedRequest,
) -> Result<(), EmailEnvelopeMismatch> {
    if bytes.is_empty() || bytes.len() > MAX_REQUEST_BODY_BYTES {
        return Err(EmailEnvelopeMismatch::Bound);
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| EmailEnvelopeMismatch::Malformed)?;
    decode_email_envelope(&value)?;
    let canonical = serde_json::to_vec(&value).map_err(|_| EmailEnvelopeMismatch::Malformed)?;
    if canonical != bytes {
        return Err(EmailEnvelopeMismatch::NonCanonical);
    }
    if expected_request.body != bytes
        || expected_request.headers.len() != 3
        || expected_request.headers[0]
            != (
                "content-type".into(),
                "application/vnd.semaprax.email.v1+json".into(),
            )
        || expected_request.headers[1].0 != "idempotency-key"
        || expected_request.headers[2].0 != "x-semaprax-delivery-id"
        || !valid_identity(&expected_request.headers[1].1)
        || !valid_identity(&expected_request.headers[2].1)
    {
        return Err(EmailEnvelopeMismatch::PreparedRequest);
    }
    Ok(())
}

fn decode_email_envelope(value: &serde_json::Value) -> Result<(), EmailEnvelopeMismatch> {
    const KEYS: [&str; 7] = [
        "attachments",
        "body_hex",
        "recipients",
        "reply_to",
        "schema",
        "sender",
        "subject",
    ];
    let object = value.as_object().ok_or(EmailEnvelopeMismatch::Malformed)?;
    if object.len() != KEYS.len() || !KEYS.iter().all(|key| object.contains_key(*key)) {
        return Err(EmailEnvelopeMismatch::Malformed);
    }
    let text = |key: &str| {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .ok_or(EmailEnvelopeMismatch::Malformed)
    };
    if text("schema")? != "semaprax.outbound.email-request.v1" {
        return Err(EmailEnvelopeMismatch::Schema);
    }
    let recipients = object
        .get("recipients")
        .and_then(serde_json::Value::as_array)
        .ok_or(EmailEnvelopeMismatch::Malformed)?;
    if recipients.is_empty() || recipients.len() > MAX_EMAIL_RECIPIENTS {
        return Err(EmailEnvelopeMismatch::Bound);
    }
    let recipients = recipients
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or(EmailEnvelopeMismatch::Malformed)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let reply_to = match object
        .get("reply_to")
        .ok_or(EmailEnvelopeMismatch::Malformed)?
    {
        serde_json::Value::Null => None,
        value => Some(
            value
                .as_str()
                .map(str::to_owned)
                .ok_or(EmailEnvelopeMismatch::Malformed)?,
        ),
    };
    let attachments = object
        .get("attachments")
        .and_then(serde_json::Value::as_array)
        .ok_or(EmailEnvelopeMismatch::Malformed)?;
    if attachments.len() > MAX_EMAIL_ATTACHMENTS {
        return Err(EmailEnvelopeMismatch::Bound);
    }
    let attachments = attachments
        .iter()
        .map(decode_email_attachment)
        .collect::<Result<Vec<_>, _>>()?;
    let request = EmailRequest {
        endpoint: "https://email-envelope.invalid/".into(),
        delivery_id: "email-envelope".into(),
        idempotency_key: "email-envelope".into(),
        sender: text("sender")?.to_owned(),
        recipients,
        reply_to,
        subject: text("subject")?.to_owned(),
        body: decode_lower_hex(text("body_hex")?, MAX_EMAIL_BODY_BYTES)?,
        attachments,
        deadline_ms: 1,
    };
    validate_email_members(&request).map_err(|refusal| match refusal {
        Refusal::RequestTooLarge | Refusal::CardinalityExceeded => EmailEnvelopeMismatch::Bound,
        _ => EmailEnvelopeMismatch::Malformed,
    })
}

fn decode_email_attachment(
    value: &serde_json::Value,
) -> Result<EmailAttachment, EmailEnvelopeMismatch> {
    const KEYS: [&str; 3] = ["body_hex", "media_type", "name"];
    let object = value.as_object().ok_or(EmailEnvelopeMismatch::Malformed)?;
    if object.len() != KEYS.len() || !KEYS.iter().all(|key| object.contains_key(*key)) {
        return Err(EmailEnvelopeMismatch::Malformed);
    }
    let text = |key: &str| {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .ok_or(EmailEnvelopeMismatch::Malformed)
    };
    Ok(EmailAttachment {
        name: text("name")?.to_owned(),
        media_type: text("media_type")?.to_owned(),
        body: decode_lower_hex(text("body_hex")?, MAX_EMAIL_ATTACHMENT_BYTES)?,
    })
}

fn decode_lower_hex(value: &str, maximum_bytes: usize) -> Result<Vec<u8>, EmailEnvelopeMismatch> {
    use crate::digest_hex::HexError;
    crate::digest_hex::try_decode_bytes(value, maximum_bytes).map_err(|error| match error {
        HexError::Length => EmailEnvelopeMismatch::Bound,
        HexError::Digit => EmailEnvelopeMismatch::Malformed,
    })
}

fn validate_email(policy: &OutboundPolicy, request: &EmailRequest) -> Result<String, Refusal> {
    let origin = validate_common(policy, &request.endpoint, request.deadline_ms)?;
    if !valid_identity(&request.delivery_id) || !valid_identity(&request.idempotency_key) {
        return Err(Refusal::InvalidIdentity);
    }
    validate_email_members(request)?;
    Ok(origin)
}

fn validate_email_members(request: &EmailRequest) -> Result<(), Refusal> {
    if request.recipients.is_empty() || request.recipients.len() > MAX_EMAIL_RECIPIENTS {
        return Err(Refusal::InvalidEmail);
    }
    if request.body.len() > MAX_EMAIL_BODY_BYTES
        || request.attachments.len() > MAX_EMAIL_ATTACHMENTS
    {
        return Err(Refusal::RequestTooLarge);
    }
    if !email_address_admitted(&request.sender)
        || request
            .reply_to
            .as_deref()
            .is_some_and(|value| !email_address_admitted(value))
        || request
            .recipients
            .iter()
            .any(|value| !email_address_admitted(value))
    {
        return Err(Refusal::InvalidEmail);
    }
    if request.recipients.iter().collect::<BTreeSet<_>>().len() != request.recipients.len() {
        return Err(Refusal::CardinalityExceeded);
    }
    if request.subject.is_empty()
        || request.subject.len() > MAX_EMAIL_SUBJECT_BYTES
        || contains_control(&request.subject)
    {
        return Err(Refusal::InvalidEmail);
    }
    if request.attachments.iter().any(|attachment| {
        !valid_attachment_name(&attachment.name) || !valid_media_type(&attachment.media_type)
    }) {
        return Err(Refusal::InvalidEmail);
    }
    if request
        .attachments
        .iter()
        .any(|attachment| attachment.body.len() > MAX_EMAIL_ATTACHMENT_BYTES)
    {
        return Err(Refusal::RequestTooLarge);
    }
    if request
        .attachments
        .iter()
        .map(|attachment| &attachment.name)
        .collect::<BTreeSet<_>>()
        .len()
        != request.attachments.len()
    {
        return Err(Refusal::CardinalityExceeded);
    }
    Ok(())
}

fn email_address_admitted(address: &str) -> bool {
    let bytes = address.as_bytes();
    if !(3..=254).contains(&bytes.len()) || !address.is_ascii() {
        return false;
    }
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    address.matches('@').count() == 1
        && (1..=64).contains(&local.len())
        && local.split('.').all(valid_local_atom)
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && (1..=255).contains(&domain.len())
        && domain.contains('.')
        && domain.split('.').all(valid_domain_label)
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

fn valid_local_atom(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'/'
                        | b'='
                        | b'?'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'{'
                        | b'|'
                        | b'}'
                        | b'~'
                )
        })
}

fn valid_domain_label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn valid_attachment_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_EMAIL_ATTACHMENT_NAME_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_media_type(value: &str) -> bool {
    let Some((kind, subtype)) = value.split_once('/') else {
        return false;
    };
    !kind.is_empty()
        && !subtype.is_empty()
        && value.matches('/').count() == 1
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'/' | b'!'
                        | b'#'
                        | b'$'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}
