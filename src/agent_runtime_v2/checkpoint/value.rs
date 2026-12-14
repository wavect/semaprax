//! Closed flat retained values; no recursive or ambient carrier admission.
use super::*;
use crate::hir::DeclarationId;
use crate::interpreter::retained_call::{RetainedField, RetainedRecord};

const MAX_EFFECT_FIELDS: usize = 8;
const MAX_VALUE_BYTES: usize = 65536;

pub(super) fn identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 240
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}
pub(super) fn encode(value: &RetainedValue) -> Result<Value, Diagnostic> {
    Ok(match value {
        RetainedValue::Bool(v) => json!({"kind":"bool","value":v}),
        RetainedValue::I32(v) => json!({"kind":"i32","value":v.to_string()}),
        RetainedValue::I64(v) => json!({"kind":"i64","value":v.to_string()}),
        RetainedValue::U8(v) => json!({"kind":"u8","value":v.to_string()}),
        RetainedValue::Usize(v) => json!({"kind":"usize","value":v.to_string()}),
        RetainedValue::Bytes(v) => {
            if v.len() > MAX_VALUE_BYTES {
                return Err(rejected("value.bytes"));
            }
            let mut object = serde_json::Map::new();
            object.insert("kind".into(), Value::from("bytes"));
            object.insert(
                "value".into(),
                Value::String(crate::digest_hex::encode_bytes(v)),
            );
            Value::Object(object)
        }
        RetainedValue::Record(record) => {
            let mut fields = Vec::new();
            visit_fields(record, |field| {
                fields.push(Value::from_iter([
                    ("field", Value::from(field.field.as_str())),
                    ("value", encode(&field.value)?),
                ]));
                Ok(())
            })?;
            Value::from_iter([
                ("kind", Value::from("record")),
                ("record", Value::from(record.record.as_str())),
                ("fields", Value::Array(fields)),
            ])
        }
        _ => return Err(rejected("value.kind")),
    })
}

// Keep validation interleaved with encoding so the first rejected field wins.
// Decoded children have already passed the scalar codec.
fn visit_fields(
    record: &RetainedRecord,
    mut visit: impl FnMut(&RetainedField) -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    if !identifier(record.record.as_str()) || record.fields.is_empty() || record.fields.len() > 32 {
        return Err(rejected("value.record"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for field in &record.fields {
        if !identifier(field.field.as_str())
            || !seen.insert(&field.field)
            || matches!(
                field.value,
                RetainedValue::Record(_) | RetainedValue::Variant(_)
            )
        {
            return Err(rejected("value.record.field"));
        }
        visit(field)?;
    }
    Ok(())
}

pub(super) fn decode(v: &Value) -> Result<RetainedValue, Diagnostic> {
    let kind = codec::text(v, "kind")?;
    if kind == "record" {
        codec::keys(v, &["kind", "record", "fields"])?;
        let record = codec::text(v, "record")?;
        let fields = v["fields"]
            .as_array()
            .ok_or_else(|| rejected("value.fields"))?;
        if fields.len() > 32 {
            return Err(rejected("value.fields"));
        }
        let fields: Result<Vec<_>, Diagnostic> = fields
            .iter()
            .map(|field| {
                codec::keys(field, &["field", "value"])?;
                if field["value"]["kind"] == "record" {
                    return Err(rejected("value.depth"));
                }
                Ok(RetainedField {
                    field: DeclarationId::new(codec::text(field, "field")?),
                    value: decode(&field["value"])?,
                })
            })
            .collect();
        let record = RetainedRecord {
            record: DeclarationId::new(record),
            fields: fields?,
        };
        visit_fields(&record, |_| Ok(()))?;
        return Ok(RetainedValue::Record(record));
    }
    codec::keys(v, &["kind", "value"])?;
    let integer = || v["value"].as_str().ok_or_else(|| rejected("value.integer"));
    let value = match kind {
        "bool" => RetainedValue::Bool(v["value"].as_bool().ok_or_else(|| rejected("value.bool"))?),
        "i32" => RetainedValue::I32(integer()?.parse().map_err(|_| rejected("value.i32"))?),
        "i64" => RetainedValue::I64(integer()?.parse().map_err(|_| rejected("value.i64"))?),
        "u8" => RetainedValue::U8(integer()?.parse().map_err(|_| rejected("value.u8"))?),
        "usize" => RetainedValue::Usize(integer()?.parse().map_err(|_| rejected("value.usize"))?),
        "bytes" => {
            // Exact keys and strict lowercase pairs already prove canonical form.
            let bytes = crate::digest_hex::decode_bytes(integer()?, MAX_VALUE_BYTES)
                .ok_or_else(|| rejected("value.hex"))?;
            return Ok(RetainedValue::Bytes(bytes));
        }
        _ => return Err(rejected("value.kind")),
    };
    if encode(&value)? != *v {
        return Err(rejected("value.canonical"));
    }
    Ok(value)
}
// The transport permits at most eight fields. Looking back over the
// validated prefix takes at most 28 comparisons and needs no index.
fn validate_effect_fields(values: &[(String, RetainedValue)]) -> Result<(), Diagnostic> {
    if values.len() > MAX_EFFECT_FIELDS {
        return Err(rejected("effect.fields"));
    }
    for (index, (id, value)) in values.iter().enumerate() {
        if !identifier(id)
            || values[..index].iter().any(|(other, _)| other == id)
            || !matches!(
                value,
                RetainedValue::Bool(_)
                    | RetainedValue::I32(_)
                    | RetainedValue::I64(_)
                    | RetainedValue::U8(_)
                    | RetainedValue::Usize(_)
            )
        {
            return Err(rejected("effect.field"));
        }
    }
    Ok(())
}

pub(super) fn fields(values: &[(String, RetainedValue)]) -> Result<Value, Diagnostic> {
    validate_effect_fields(values)?;
    let mut result = Vec::with_capacity(values.len());
    for (id, value) in values {
        result.push(Value::from_iter([
            ("field", Value::from(id.as_str())),
            ("value", encode(value)?),
        ]));
    }
    Ok(Value::Array(result))
}

pub(super) fn decode_fields(v: &Value) -> Result<Vec<(String, RetainedValue)>, Diagnostic> {
    let entries = v.as_array().ok_or_else(|| rejected("effect.fields"))?;
    if entries.len() > MAX_EFFECT_FIELDS {
        return Err(rejected("effect.fields"));
    }
    let result: Result<Vec<_>, Diagnostic> = entries
        .iter()
        .map(|row| {
            codec::keys(row, &["field", "value"])?;
            Ok((
                codec::text(row, "field")?.to_owned(),
                decode(&row["value"])?,
            ))
        })
        .collect();
    let result = result?;
    validate_effect_fields(&result)?;
    Ok(result)
}

/// Exact bytes of the existing typed-effect transport, independently measured.
pub(super) fn transport_bytes(values: &[(String, RetainedValue)]) -> Result<u64, Diagnostic> {
    validate_effect_fields(values)?;
    let mut bytes =
        b"{\"schema\":\"semaprax.agent-effect-fields.v1\",\"fields\":[]}\n".len() as u64;
    for (index, (id, value)) in values.iter().enumerate() {
        bytes += id.len() as u64 + 5 + crate::agent_lifecycle::encode_value(value).len() as u64;
        bytes += u64::from(index != 0);
    }
    Ok(bytes)
}
