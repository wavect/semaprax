//! The closed JSON shape shared by both offline package resolver wire versions.
//! Each parent supplies its schema, nesting limit, and diagnostics.
use crate::diagnostic::{quote_json, Diagnostic};
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) fn validate_payload(payload: &Value, schema: &str) -> Result<(), String> {
    require_keys(
        payload,
        &[
            "schema",
            "requirements",
            "target",
            "allowed_capabilities",
            "catalog",
            "selected",
            "lock_digest",
            "lock_bytes",
            "lock",
            "limits",
            "budget",
            "nonclaims",
        ],
        "payload",
    )?;
    if payload["schema"].as_str() != Some(schema)
        || payload["requirements"].as_array().is_none()
        || payload["target"].as_str().is_none()
        || payload["allowed_capabilities"].as_array().is_none()
        || payload["selected"].as_array().is_none()
        || payload["lock_digest"].as_str().is_none()
        || payload["lock_bytes"].as_u64().is_none()
        || payload["lock"].as_object().is_none()
        || payload["nonclaims"].as_array().is_none()
    {
        return Err("resolution payload member type is invalid".to_owned());
    }
    let requirements = payload["requirements"]
        .as_array()
        .ok_or_else(|| "requirements must be array".to_owned())?;
    for row in requirements {
        require_keys(row, &["package", "range"], "requirement row")?;
        require_strings(row, &["package", "range"], "requirement row")?;
    }
    let selected = payload["selected"]
        .as_array()
        .ok_or_else(|| "selected must be array".to_owned())?;
    for row in selected {
        require_keys(
            row,
            &["package", "version", "subject_digest", "subject_bytes"],
            "selected row",
        )?;
        require_strings(
            row,
            &["package", "version", "subject_digest"],
            "selected row",
        )?;
        require_numbers(row, &["subject_bytes"], "selected row")?;
    }
    require_keys(
        &payload["catalog"],
        &["subjects", "bytes", "digest"],
        "catalog binding",
    )?;
    require_numbers(
        &payload["catalog"],
        &["subjects", "bytes"],
        "catalog binding",
    )?;
    require_strings(&payload["catalog"], &["digest"], "catalog binding")?;
    require_keys(
        &payload["limits"],
        &[
            "max_requirements",
            "max_subjects",
            "max_versions_per_package",
            "max_selected_packages",
            "max_allowed_capabilities",
            "max_subject_bytes",
            "max_total_subject_bytes",
            "max_edges",
            "max_depth",
            "max_decisions",
            "max_work_units",
            "max_json_depth",
            "max_render_bytes",
            "max_output_bytes",
            "requested_max_bytes",
        ],
        "limits",
    )?;
    require_numbers(
        &payload["limits"],
        &[
            "max_requirements",
            "max_subjects",
            "max_versions_per_package",
            "max_selected_packages",
            "max_allowed_capabilities",
            "max_subject_bytes",
            "max_total_subject_bytes",
            "max_edges",
            "max_depth",
            "max_decisions",
            "max_work_units",
            "max_json_depth",
            "max_render_bytes",
            "max_output_bytes",
            "requested_max_bytes",
        ],
        "limits",
    )?;
    require_keys(
        &payload["budget"],
        &[
            "used_subjects",
            "used_subject_bytes",
            "used_selected_packages",
            "used_edges",
            "used_depth",
            "used_decisions",
            "used_allowed_capabilities",
            "used_work_units",
        ],
        "budget",
    )?;
    require_numbers(
        &payload["budget"],
        &[
            "used_subjects",
            "used_subject_bytes",
            "used_selected_packages",
            "used_edges",
            "used_depth",
            "used_decisions",
            "used_allowed_capabilities",
            "used_work_units",
        ],
        "budget",
    )?;
    if payload["allowed_capabilities"]
        .as_array()
        .is_some_and(|values| values.iter().any(|value| value.as_str().is_none()))
        || payload["nonclaims"]
            .as_array()
            .is_some_and(|values| values.iter().any(|value| value.as_str().is_none()))
    {
        return Err("resolution string array member is invalid".to_owned());
    }
    Ok(())
}

pub(crate) fn require_keys(value: &Value, keys: &[&str], label: &str) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{label} must be object"))?;
    if object.len() != keys.len() || keys.iter().any(|key| !object.contains_key(*key)) {
        return Err(format!("{label} keys are not the closed schema"));
    }
    Ok(())
}

fn require_strings(value: &Value, keys: &[&str], label: &str) -> Result<(), String> {
    if keys.iter().any(|key| value[*key].as_str().is_none()) {
        return Err(format!("{label} string member is invalid"));
    }
    Ok(())
}

fn require_numbers(value: &Value, keys: &[&str], label: &str) -> Result<(), String> {
    if keys.iter().any(|key| value[*key].as_u64().is_none()) {
        return Err(format!("{label} integer member is invalid"));
    }
    Ok(())
}

pub(crate) fn validate_json(
    wire: &str,
    max_depth: usize,
    wire_error: fn(&'static str) -> Diagnostic,
    limit_error: fn(&'static str) -> Diagnostic,
) -> Result<(), Diagnostic> {
    if wire.is_empty()
        || wire.starts_with('\u{feff}')
        || wire.ends_with('\n')
        || wire.contains('\r')
    {
        return Err(wire_error("resolution evidence wire is invalid"));
    }
    let mut parser = DuplicateParser {
        bytes: wire.as_bytes(),
        offset: 0,
        depth: 0,
        max_depth,
    };
    parser.value().map_err(|error| match error {
        JsonError::Wire(message) => wire_error(message),
        JsonError::Depth(message) => limit_error(message),
    })?;
    if parser.offset != parser.bytes.len() {
        return Err(wire_error("resolution evidence has trailing data"));
    }
    Ok(())
}

enum JsonError {
    Wire(&'static str),
    Depth(&'static str),
}

struct DuplicateParser<'a> {
    bytes: &'a [u8],
    offset: usize,
    depth: usize,
    max_depth: usize,
}

impl DuplicateParser<'_> {
    fn value(&mut self) -> Result<(), JsonError> {
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(|_| ()),
            Some(b't') => self.literal(b"true"),
            Some(b'f') => self.literal(b"false"),
            Some(b'n') => self.literal(b"null"),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(JsonError::Wire("resolution evidence JSON token is invalid")),
        }
    }

    fn object(&mut self) -> Result<(), JsonError> {
        self.enter(b'{')?;
        let mut keys = BTreeSet::new();
        if self.take(b'}') {
            return self.leave();
        }
        loop {
            let key = self.string()?;
            if !keys.insert(key) {
                return Err(JsonError::Wire(
                    "resolution evidence contains duplicate key",
                ));
            }
            self.expect(b':')?;
            self.value()?;
            if self.take(b'}') {
                return self.leave();
            }
            self.expect(b',')?;
        }
    }

    fn array(&mut self) -> Result<(), JsonError> {
        self.enter(b'[')?;
        if self.take(b']') {
            return self.leave();
        }
        loop {
            self.value()?;
            if self.take(b']') {
                return self.leave();
            }
            self.expect(b',')?;
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        let start = self.offset;
        self.expect(b'"')?;
        let mut escaped = false;
        while let Some(byte) = self.peek() {
            self.offset += 1;
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                let slice = std::str::from_utf8(&self.bytes[start..self.offset])
                    .map_err(|_| JsonError::Wire("resolution evidence is not UTF-8"))?;
                let decoded: String = serde_json::from_str(slice)
                    .map_err(|_| JsonError::Wire("resolution evidence string is invalid"))?;
                if quote_json(&decoded) != slice {
                    return Err(JsonError::Wire(
                        "resolution evidence string is not canonically quoted",
                    ));
                }
                return Ok(decoded);
            } else if byte < 0x20 {
                return Err(JsonError::Wire(
                    "resolution evidence string has control byte",
                ));
            }
        }
        Err(JsonError::Wire(
            "resolution evidence string is unterminated",
        ))
    }

    fn number(&mut self) -> Result<(), JsonError> {
        let start = self.offset;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.offset += 1;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.offset])
            .map_err(|_| JsonError::Wire("resolution evidence number is invalid"))?;
        if slice.is_empty() || (slice.len() > 1 && slice.starts_with('0')) {
            return Err(JsonError::Wire(
                "resolution evidence integer is not canonical nonnegative decimal",
            ));
        }
        slice
            .parse::<u64>()
            .map(|_| ())
            .map_err(|_| JsonError::Wire("resolution evidence integer overflows u64"))
    }

    fn literal(&mut self, literal: &[u8]) -> Result<(), JsonError> {
        if self.bytes.get(self.offset..self.offset + literal.len()) == Some(literal) {
            self.offset += literal.len();
            Ok(())
        } else {
            Err(JsonError::Wire("resolution evidence literal is invalid"))
        }
    }

    fn enter(&mut self, byte: u8) -> Result<(), JsonError> {
        self.expect(byte)?;
        self.depth = self
            .depth
            .checked_add(1)
            .ok_or(JsonError::Depth("resolution JSON depth overflow"))?;
        if self.depth > self.max_depth {
            return Err(JsonError::Depth("resolution JSON depth exceeds limit"));
        }
        Ok(())
    }

    fn leave(&mut self) -> Result<(), JsonError> {
        self.depth = self
            .depth
            .checked_sub(1)
            .ok_or(JsonError::Wire("resolution JSON depth underflow"))?;
        Ok(())
    }

    fn expect(&mut self, byte: u8) -> Result<(), JsonError> {
        if self.take(byte) {
            Ok(())
        } else {
            Err(JsonError::Wire(
                "resolution evidence punctuation is invalid",
            ))
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.offset += 1;
            true
        } else {
            false
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.offset).copied()
    }
}
