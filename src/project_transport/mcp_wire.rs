//! Common JSON-RPC wire operations for the image and workspace MCP sessions.
use super::codec;
use serde_json::{json, Map, Value};

const MAX_DEPTH: usize = 128;
const MAX_NODES: usize = 32_768;
const MAX_ID_BYTES: usize = 128;

pub(crate) type RpcResult = Result<Value, (i64, String)>;

pub(crate) struct Request {
    pub(crate) id: Option<Value>,
    pub(crate) method: String,
    pub(crate) params: Option<Value>,
}

pub(crate) fn decode_object(
    frame: &[u8],
    structure_error: &str,
) -> Result<Map<String, Value>, (i64, String)> {
    let value: Value = serde_json::from_slice(frame)
        .map_err(|_| (-32700, "request is not valid bounded JSON".into()))?;
    if !within_tree_limits(&value, 0, &mut 0) {
        return Err((-32600, structure_error.into()));
    }
    // The duplicate-key scanner assumes valid JSON. Preserve this order so
    // malformed and oversized trees fail at their original parsing frontier.
    codec::scan_closed_request(frame).map_err(|error| (error.code, error.message))?;
    match value {
        Value::Object(object) => Ok(object),
        _ => Err((-32600, "request must be one object".into())),
    }
}

fn within_tree_limits(value: &Value, depth: usize, nodes: &mut usize) -> bool {
    *nodes += 1;
    if depth > MAX_DEPTH || *nodes > MAX_NODES {
        return false;
    }
    match value {
        Value::Array(values) => values
            .iter()
            .all(|v| within_tree_limits(v, depth + 1, nodes)),
        Value::Object(values) => values
            .values()
            .all(|v| within_tree_limits(v, depth + 1, nodes)),
        _ => true,
    }
}

impl Request {
    pub(crate) fn from_members(
        mut object: Map<String, Value>,
        invalid_id: &str,
    ) -> Result<Self, (i64, String)> {
        let method = match object.remove("method") {
            Some(Value::String(method))
                if !method.is_empty()
                    && method.len() <= 128
                    && !method.chars().any(char::is_control) =>
            {
                method
            }
            _ => return Err((-32600, "method must be a bounded string".into())),
        };
        let id = object.remove("id");
        if id.as_ref().is_some_and(|id| match id {
            Value::String(text) => text.len() > MAX_ID_BYTES,
            Value::Number(number) => !(number.is_i64() || number.is_u64()),
            _ => true,
        }) {
            return Err((-32600, invalid_id.into()));
        }
        Ok(Self {
            id,
            method,
            params: object.remove("params"),
        })
    }
}

pub(crate) fn parameters(params: &Option<Value>, allowed: &[&str]) -> Result<(), (i64, String)> {
    match params {
        None => Ok(()),
        Some(Value::Object(params)) => checked_parameters(params, allowed),
        _ => Err((-32602, "params must be an object".into())),
    }
}

pub(crate) fn checked_parameters(
    params: &Map<String, Value>,
    allowed: &[&str],
) -> Result<(), (i64, String)> {
    if params
        .keys()
        .any(|key| key != "_meta" && !allowed.contains(&key.as_str()))
        || params.get("_meta").is_some_and(|meta| !meta.is_object())
    {
        return Err((
            -32602,
            "unexpected parameter or invalid _meta object".into(),
        ));
    }
    Ok(())
}

pub(crate) fn rpc_result(id: &Value, result: Value) -> Vec<u8> {
    json!({"jsonrpc":"2.0","id":id,"result":result})
        .to_string()
        .into_bytes()
}

pub(crate) fn rpc_error(id: &Value, code: i64, message: &str) -> Vec<u8> {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
        .to_string()
        .into_bytes()
}

pub(crate) fn escape_json_bytes(bytes: &[u8], output: &mut Vec<u8>) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &byte in bytes {
        match byte {
            b'"' | b'\\' => {
                output.push(b'\\');
                output.push(byte);
            }
            0..=31 => {
                output.extend_from_slice(b"\\u00");
                output.push(HEX[(byte >> 4) as usize]);
                output.push(HEX[(byte & 15) as usize]);
            }
            _ => output.push(byte),
        }
    }
}
