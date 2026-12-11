//! Shared envelope layout and bounded validation for semantic lock versions.
use serde_json::Value;

use crate::bounded_output::bformat as bf;
use crate::diagnostic::{quote_json, Diagnostic};
use crate::digest_hex::budgeted_payload_digest as domain_digest;

pub(crate) struct WireProfile {
    pub(crate) max_depth: usize,
    pub(crate) max_work: usize,
    pub(crate) wire_code: &'static str,
    pub(crate) limit_code: &'static str,
    pub(crate) authentication_code: &'static str,
}

pub(crate) fn render_wrapper(schema: &str, domain: &[u8], payload: &str) -> String {
    bf!(
        "{{\"schema\":{},\"digest\":{},\"bytes\":{},\"payload\":{}}}",
        quote_json(schema),
        quote_json(&domain_digest(domain, payload.as_bytes())),
        payload.len(),
        payload
    )
}

impl WireProfile {
    pub(crate) fn wire_error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::io(self.wire_code, message)
    }

    pub(crate) fn limit_error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::io(self.limit_code, message)
    }

    pub(crate) fn authentication_error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::io(self.authentication_code, message)
    }

    pub(crate) fn required_str<'a>(
        &self,
        value: &'a Value,
        key: &str,
    ) -> Result<&'a str, Diagnostic> {
        value
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| self.wire_error(format!("{key} must be string")))
    }

    pub(crate) fn charge(&self, work: &mut usize, units: usize) -> Result<(), Diagnostic> {
        *work = work
            .checked_add(units)
            .ok_or_else(|| self.limit_error("work overflow"))?;
        if *work > self.max_work {
            return Err(self.limit_error("work exceeds limit"));
        }
        Ok(())
    }

    pub(crate) fn parse_wrapper<'a>(
        &self,
        wire: &'a str,
        schema: &str,
        domain: &[u8],
        label: &str,
    ) -> Result<&'a str, Diagnostic> {
        self.validate_json_depth(wire)?;
        if wire.is_empty()
            || wire.starts_with('\u{feff}')
            || wire.ends_with('\n')
            || wire.contains('\r')
        {
            return Err(self.wire_error(format!("{label} wire invalid")));
        }
        let value: Value = serde_json::from_str(wire)
            .map_err(|_| self.wire_error(format!("{label} is not JSON")))?;
        let object = value
            .as_object()
            .ok_or_else(|| self.wire_error(format!("{label} must be object")))?;
        if object.len() != 4 || value["schema"].as_str() != Some(schema) {
            return Err(self.wire_error(format!("{label} shape/schema invalid")));
        }
        let marker = "\"payload\":";
        let offset = wire
            .find(marker)
            .ok_or_else(|| self.wire_error(format!("{label} payload missing")))?
            + marker.len();
        let payload = &wire[offset..wire.len() - 1];
        if value["bytes"].as_u64() != Some(payload.len() as u64)
            || value["digest"].as_str() != Some(domain_digest(domain, payload.as_bytes()).as_str())
        {
            return Err(self.authentication_error(format!("{label} digest/bytes mismatch")));
        }
        if render_wrapper(schema, domain, payload) != wire {
            return Err(self.wire_error(format!("{label} wrapper noncanonical")));
        }
        Ok(payload)
    }

    fn validate_json_depth(&self, wire: &str) -> Result<(), Diagnostic> {
        use crate::json_depth::{check_wire_nesting, WireNestingError};

        check_wire_nesting(wire, self.max_depth).map_err(|error| match error {
            WireNestingError::DepthExceeded => self.limit_error("JSON depth exceeds limit"),
            WireNestingError::UnexpectedClose => self.wire_error("JSON nesting underflow"),
            WireNestingError::Incomplete => self.wire_error("JSON nesting is incomplete"),
        })
    }
}
