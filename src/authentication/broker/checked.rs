//! Derive one inert credential-use request from checked source.
//!
//! The selected function is effect-free and returns only the closed
//! `secret.request` record. The result names a use; it carries no credential
//! and grants no authority. Every refusal is the closed [`Refusal::Invalid`]
//! tag, so compiler diagnostics and source text never reach the caller.

use sha2::{Digest as _, Sha256};

use super::{valid_label, Refusal, Request};
use crate::hir::{self, DeclarationId, ResolvedFunction, ResolvedProgram, ResolvedType};
use crate::interpreter::retained_call::{
    evaluate_retained_call, prepare_retained_call, RetainedCallOutcome, RetainedField,
    RetainedRecord, RetainedValue,
};

const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_ENTRY_BYTES: usize = 256;
const MAX_STEPS: usize = 100_000;
const REVISION_DOMAIN: &[u8] = b"semaprax.secret-request.v1\0";
/// Diagnostic label only; no file is opened.
const SOURCE_LABEL: &str = "secret-request.spx";

const RECORD_ID: &str = "secret.request";
/// Declared order: four `string` labels, then the `i64` expiry.
const FIELD_IDS: [&str; 5] = [
    "secret.reference",
    "secret.purpose",
    "secret.consumer",
    "secret.operation",
    EXPIRES_ID,
];
const EXPIRES_ID: &str = "secret.expires";

impl Request {
    /// Check `source`, run its zero-argument function `entry` and bind the
    /// returned scope to those exact source bytes.
    ///
    /// The request is a claim made by the program. Only a host broker can
    /// approve it.
    pub fn evaluate(source: &str, entry: &str) -> Result<Self, Refusal> {
        if source.len() > MAX_SOURCE_BYTES || !entry_is_bounded(entry) {
            return Err(Refusal::Invalid);
        }
        let checked = crate::check(source, SOURCE_LABEL).map_err(|_| Refusal::Invalid)?;
        let program = hir::resolve(&checked).map_err(|_| Refusal::Invalid)?;
        let function = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == entry)
            .ok_or(Refusal::Invalid)?;
        if !signature_is_exact(&program, function) {
            return Err(Refusal::Invalid);
        }
        // Preparation validates the HIR, requires an explicit entry identity
        // and admits only effect-free functions throughout the call closure.
        let prepared = prepare_retained_call(&program, entry).map_err(|_| Refusal::Invalid)?;
        let evaluation = evaluate_retained_call(&program, &prepared, &[], MAX_STEPS)
            .map_err(|_| Refusal::Invalid)?;
        let RetainedCallOutcome::Returned(RetainedValue::Record(record)) = evaluation.outcome
        else {
            return Err(Refusal::Invalid);
        };
        decode(source, entry, record)
    }
}

fn entry_is_bounded(entry: &str) -> bool {
    !entry.is_empty() && entry.len() <= MAX_ENTRY_BYTES && !entry.chars().any(char::is_control)
}

fn signature_is_exact(program: &ResolvedProgram, function: &ResolvedFunction) -> bool {
    if !function.params.is_empty() || !function.effects.is_empty() || function.yields.is_some() {
        return false;
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = &function.return_type
    else {
        return false;
    };
    let Some(fields) = program.declarations.record_fields(declaration) else {
        return false;
    };
    declaration.as_str() == RECORD_ID
        && arguments.is_empty()
        && program
            .declarations
            .declaration(declaration)
            .is_some_and(|item| item.kind == hir::DeclarationKind::Record)
        && is_explicit(program, declaration)
        && fields.len() == FIELD_IDS.len()
        // The declared type separates `string` from `Bytes`: both arrive as
        // `RetainedValue::Bytes` after evaluation.
        && fields.iter().zip(FIELD_IDS).all(|(field, id)| {
            let expected = if id == EXPIRES_ID {
                ResolvedType::I64
            } else {
                ResolvedType::String
            };
            field.id.as_str() == id && field.ty == expected && is_explicit(program, &field.id)
        })
}

fn is_explicit(program: &ResolvedProgram, id: &DeclarationId) -> bool {
    program
        .declarations
        .declaration(id)
        .is_some_and(|item| item.identity_origin == hir::IdentityOrigin::Explicit)
}

fn decode(source: &str, entry: &str, record: RetainedRecord) -> Result<Request, Refusal> {
    if record.record.as_str() != RECORD_ID {
        return Err(Refusal::Invalid);
    }
    let [reference, purpose, consumer, operation, expires] =
        <[RetainedField; 5]>::try_from(record.fields).map_err(|_| Refusal::Invalid)?;
    let reference = label(reference, FIELD_IDS[0])?;
    let purpose = label(purpose, FIELD_IDS[1])?;
    let consumer = label(consumer, FIELD_IDS[2])?;
    let operation = label(operation, FIELD_IDS[3])?;
    let expires = match expires {
        RetainedField {
            field,
            value: RetainedValue::I64(value),
        } if field.as_str() == EXPIRES_ID && value > 0 => {
            u64::try_from(value).map_err(|_| Refusal::Invalid)?
        }
        _ => return Err(Refusal::Invalid),
    };
    let revision = revision(
        source,
        entry,
        [&reference, &purpose, &consumer, &operation],
        expires,
    );
    Ok(Request {
        reference,
        purpose,
        consumer,
        operation,
        expires,
        revision,
        entry: entry.to_owned(),
    })
}

fn label(field: RetainedField, id: &str) -> Result<String, Refusal> {
    if field.field.as_str() != id {
        return Err(Refusal::Invalid);
    }
    let RetainedValue::Bytes(bytes) = field.value else {
        return Err(Refusal::Invalid);
    };
    let value = String::from_utf8(bytes).map_err(|_| Refusal::Invalid)?;
    if !valid_label(&value) {
        return Err(Refusal::Invalid);
    }
    Ok(value)
}

/// Each text is length-prefixed, so no two inputs share one encoding.
fn revision(source: &str, entry: &str, scope: [&str; 4], expires: u64) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(REVISION_DOMAIN);
    for text in [source, entry].into_iter().chain(scope) {
        hash.update((text.len() as u64).to_be_bytes());
        hash.update(text.as_bytes());
    }
    hash.update(expires.to_be_bytes());
    hash.finalize().into()
}
