use super::*;

pub(super) fn validate_json_depth(source: &str) -> Result<(), Vec<Diagnostic>> {
    let mut depth = 0usize;
    let mut string = false;
    let mut escape = false;
    for byte in source.bytes() {
        if string {
            if escape {
                escape = false;
            } else if byte == b'\\' {
                escape = true;
            } else if byte == b'"' {
                string = false;
            }
            continue;
        }
        match byte {
            b'"' => string = true,
            b'{' | b'[' => {
                depth = depth
                    .checked_add(1)
                    .ok_or_else(|| limit("json_depth", semantic_workspace::MAX_JSON_DEPTH))?;
                if depth > semantic_workspace::MAX_JSON_DEPTH {
                    return Err(limit("json_depth", semantic_workspace::MAX_JSON_DEPTH));
                }
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1).ok_or_else(|| {
                    grammar("Semantic Workspace Change proposal JSON is unbalanced")
                })?;
            }
            _ => {}
        }
    }
    if string || depth != 0 {
        return Err(grammar(
            "Semantic Workspace Change proposal JSON is unbalanced",
        ));
    }
    Ok(())
}

pub(crate) enum StrictNestingError {
    DepthExceeded,
    Unbalanced,
}

/// Check delimiters and string boundaries before an evidence parser reads JSON.
pub(crate) fn validate_strict_json_nesting<const MAX_DEPTH: usize>(
    source: &str,
) -> Result<(), StrictNestingError> {
    let mut stack = [0; MAX_DEPTH];
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in source.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                let slot = stack
                    .get_mut(depth)
                    .ok_or(StrictNestingError::DepthExceeded)?;
                *slot = if byte == b'{' { b'}' } else { b']' };
                depth += 1;
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1).ok_or(StrictNestingError::Unbalanced)?;
                if stack[depth] != byte {
                    return Err(StrictNestingError::Unbalanced);
                }
            }
            _ => {}
        }
    }
    if in_string || escaped || depth != 0 {
        return Err(StrictNestingError::Unbalanced);
    }
    Ok(())
}
