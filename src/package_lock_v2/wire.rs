use serde_json::Value;

use crate::bounded_output::bformat as bf;
use crate::diagnostic::{quote_json, Diagnostic};
pub(super) use crate::digest_hex::budgeted_payload_digest as domain_digest;

use super::{MAX_JSON_DEPTH, MAX_WORK_UNITS};

pub(super) fn required_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, Diagnostic> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| wire_error(format!("{key} must be string")))
}

pub(super) fn charge(work: &mut usize, units: usize) -> Result<(), Diagnostic> {
    *work = work
        .checked_add(units)
        .ok_or_else(|| limit_error("work overflow"))?;
    if *work > MAX_WORK_UNITS {
        return Err(limit_error("work exceeds limit"));
    }
    Ok(())
}

pub(super) fn render_wrapper(schema: &str, domain: &[u8], payload: &str) -> String {
    bf!(
        "{{\"schema\":{},\"digest\":{},\"bytes\":{},\"payload\":{}}}",
        quote_json(schema),
        quote_json(&domain_digest(domain, payload.as_bytes())),
        payload.len(),
        payload
    )
}

pub(super) fn parse_wrapper<'a>(
    wire: &'a str,
    schema: &str,
    domain: &[u8],
    label: &str,
) -> Result<&'a str, Diagnostic> {
    validate_json_depth(wire)?;
    if wire.is_empty()
        || wire.starts_with('\u{feff}')
        || wire.ends_with('\n')
        || wire.contains('\r')
    {
        return Err(wire_error(format!("{label} wire invalid")));
    }
    let value: Value =
        serde_json::from_str(wire).map_err(|_| wire_error(format!("{label} is not JSON")))?;
    let object = value
        .as_object()
        .ok_or_else(|| wire_error(format!("{label} must be object")))?;
    if object.len() != 4 || value["schema"].as_str() != Some(schema) {
        return Err(wire_error(format!("{label} shape/schema invalid")));
    }
    let marker = "\"payload\":";
    let offset = wire
        .find(marker)
        .ok_or_else(|| wire_error(format!("{label} payload missing")))?
        + marker.len();
    let payload = &wire[offset..wire.len() - 1];
    if value["bytes"].as_u64() != Some(payload.len() as u64)
        || value["digest"].as_str() != Some(domain_digest(domain, payload.as_bytes()).as_str())
    {
        return Err(authentication_error(format!(
            "{label} digest/bytes mismatch"
        )));
    }
    if render_wrapper(schema, domain, payload) != wire {
        return Err(wire_error(format!("{label} wrapper noncanonical")));
    }
    Ok(payload)
}

fn validate_json_depth(wire: &str) -> Result<(), Diagnostic> {
    let mut depth = 0usize;
    let mut string = false;
    let mut escaped = false;
    for byte in wire.bytes() {
        if string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                string = false;
            }
        } else if byte == b'"' {
            string = true;
        } else if matches!(byte, b'{' | b'[') {
            depth = depth
                .checked_add(1)
                .ok_or_else(|| limit_error("JSON depth overflow"))?;
            if depth > MAX_JSON_DEPTH {
                return Err(limit_error("JSON depth exceeds limit"));
            }
        } else if matches!(byte, b'}' | b']') {
            depth = depth
                .checked_sub(1)
                .ok_or_else(|| wire_error("JSON nesting underflow"))?;
        }
    }
    if string || escaped || depth != 0 {
        return Err(wire_error("JSON nesting is incomplete"));
    }
    Ok(())
}

pub(super) fn option_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL501", m.into())
}
pub(super) fn wire_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL502", m.into())
}
pub(super) fn authentication_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL503", m.into())
}
pub(super) fn confusion_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL504", m.into())
}
pub(super) fn cycle_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL505", m.into())
}
pub(super) fn limit_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL506", m.into())
}
pub(super) fn replay_error(m: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-PL507", m.into())
}
