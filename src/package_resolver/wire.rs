use crate::package_resolver::evidence_shape::{require_keys, validate_json, validate_payload};

use serde_json::Value;

use crate::bounded_output::bformat as bf;
use crate::diagnostic::{quote_json, Diagnostic};
pub(super) use crate::digest_hex::budgeted_payload_digest as digest;

use super::{DIGEST_DOMAIN, MAX_JSON_DEPTH, MAX_OUTPUT_BYTES, MAX_WORK_UNITS, SCHEMA};

pub(super) fn charge(work: &mut usize, units: usize) -> Result<(), Diagnostic> {
    *work = work
        .checked_add(units)
        .ok_or_else(|| limit_error("resolver work accounting overflow"))?;
    if *work > MAX_WORK_UNITS {
        return Err(limit_error("resolver work bound exceeded"));
    }
    Ok(())
}

pub(super) fn render_wrapper(payload: &str) -> String {
    bf!(
        "{{\"schema\":{},\"digest\":{},\"bytes\":{},\"payload\":{}}}",
        quote_json(SCHEMA),
        quote_json(&digest(DIGEST_DOMAIN, payload.as_bytes())),
        payload.len(),
        payload
    )
}

pub(super) fn parse_wrapper(wire: &str) -> Result<(), Diagnostic> {
    if wire.len() > MAX_OUTPUT_BYTES {
        return Err(limit_error("resolution evidence exceeds output bound"));
    }
    validate_json(wire, MAX_JSON_DEPTH, wire_error, limit_error)?;
    let value: Value =
        serde_json::from_str(wire).map_err(|_| wire_error("resolution evidence is not JSON"))?;
    require_keys(&value, &["schema", "digest", "bytes", "payload"], "wrapper")
        .map_err(wire_error)?;
    if value["schema"].as_str() != Some(SCHEMA) {
        return Err(wire_error("resolution evidence schema is invalid"));
    }
    let marker = "\"payload\":";
    let offset = wire
        .find(marker)
        .map(|offset| offset + marker.len())
        .ok_or_else(|| wire_error("resolution payload is missing"))?;
    let payload = wire
        .get(offset..wire.len().saturating_sub(1))
        .ok_or_else(|| wire_error("resolution payload boundary is invalid"))?;
    if value["bytes"].as_u64() != Some(payload.len() as u64)
        || value["digest"].as_str() != Some(digest(DIGEST_DOMAIN, payload.as_bytes()).as_str())
    {
        return Err(replay_error(
            "resolution evidence digest/byte binding failed",
        ));
    }
    if render_wrapper(payload) != wire {
        return Err(wire_error("resolution evidence wrapper is not canonical"));
    }
    validate_payload(&value["payload"], SCHEMA).map_err(wire_error)
}

pub(super) fn required_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, Diagnostic> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| wire_error(format!("{key} must be string")))
}

pub(super) fn map_subject_error(error: &Diagnostic) -> Diagnostic {
    match error.code {
        "SPX-PL506" => limit_error("nested Subject-v2 bound failed"),
        _ => authentication_error("Subject-v2 or Report-v2 replay failed"),
    }
}

pub(super) fn map_package_build_subject_error(error: &Diagnostic) -> Diagnostic {
    match error.code {
        "SPX-PL506" | "SPX-P402" => limit_error("nested Subject-v2 or Report-v2 bound failed"),
        "SPX-PL504" => resolution_error("package-build Subject-v2 association failed"),
        _ => authentication_error("Subject-v2 or Report-v2 replay failed"),
    }
}

pub(super) fn map_lock_errors(errors: &[Diagnostic], message: &str) -> Diagnostic {
    errors.first().map_or_else(
        || resolution_error(message),
        |error| map_lock_error(error, message),
    )
}

pub(super) fn map_lock_error(error: &Diagnostic, message: &str) -> Diagnostic {
    match error.code {
        "SPX-PL506" => limit_error("nested Lock-v2 bound failed"),
        "SPX-PL507" => replay_error(message),
        "SPX-PL503" => authentication_error("nested Lock-v2 authentication failed"),
        _ => resolution_error(message),
    }
}

pub(super) fn option_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR501", message.into())
}
pub(super) fn input_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR501", message.into())
}
pub(super) fn authentication_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR502", message.into())
}
pub(super) fn resolution_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR503", message.into())
}
pub(super) fn policy_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR504", message.into())
}
pub(super) fn limit_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR505", message.into())
}
pub(super) fn wire_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR506", message.into())
}
pub(super) fn replay_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PR507", message.into())
}
