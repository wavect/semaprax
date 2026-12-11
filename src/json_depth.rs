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

pub(crate) enum WireNestingError {
    DepthExceeded,
    UnexpectedClose,
    Incomplete,
}

/// Count unquoted container delimiters before decoding a wire document.
/// Its decoder checks whether each closing delimiter matches the opening kind.
pub(crate) fn check_wire_nesting(source: &str, limit: usize) -> Result<(), WireNestingError> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for byte in source.bytes() {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'{' | b'[' => {
                if depth == limit {
                    return Err(WireNestingError::DepthExceeded);
                }
                depth += 1;
            }
            b'}' | b']' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or(WireNestingError::UnexpectedClose)?;
            }
            _ => {}
        }
    }
    if quoted || depth != 0 {
        return Err(WireNestingError::Incomplete);
    }
    Ok(())
}
