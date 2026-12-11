use serde_json::Value;

/// Check a parsed JSON tree against a depth limit, counting the root as one.
pub(crate) fn exceeds_json_depth(value: &Value, limit: usize) -> bool {
    let Some(child_limit) = limit.checked_sub(1) else {
        return true;
    };
    match value {
        Value::Array(values) => values
            .iter()
            .any(|child| exceeds_json_depth(child, child_limit)),
        Value::Object(entries) => entries
            .values()
            .any(|child| exceeds_json_depth(child, child_limit)),
        _ => false,
    }
}
