//! Render a whole row once, moving it into the envelope. Earlier profiles
//! were already inspected; paging cannot hide their generation failures.
use super::*;
use crate::project::bounded_json::serialized_len;

pub(super) fn page(
    mut envelope: Value,
    count: usize,
    offset: usize,
    maximum: usize,
    mut render: impl FnMut(usize) -> Value,
) -> Result<String, Vec<Diagnostic>> {
    if offset >= count {
        return Err(refusal(
            "codec explanation offset is outside the complete profile inventory",
        ));
    }
    envelope["profiles"] = Value::Array(Vec::new());
    let mut rows = Vec::new();
    let mut row_bytes = 0;
    for index in offset..count {
        let row = render(index);
        bind(&mut envelope, index + 1, count);
        let remaining = maximum - row_bytes;
        let Some(envelope_bytes) = serialized_len(&envelope, remaining, false) else {
            break;
        };
        // An N-row page adds N-1 commas inside the empty array and one final LF.
        let Some(bytes) = serialized_len(&row, remaining - envelope_bytes, true) else {
            break;
        };
        row_bytes += bytes;
        rows.push(row);
    }
    if rows.is_empty() {
        return Err(refusal(
            "codec explanation byte budget cannot hold one complete profile row and its binding",
        ));
    }
    bind(&mut envelope, offset + rows.len(), count);
    envelope["profiles"] = Value::Array(rows);
    let output =
        serde_json::to_string(&envelope).expect("fixed explanation fields serialize") + "\n";
    if output.len() > maximum {
        return Err(refusal(
            "codec explanation envelope exceeds its byte budget",
        ));
    }
    Ok(output)
}
fn bind(envelope: &mut Value, next: usize, count: usize) {
    envelope["next_offset"] = if next == count {
        Value::Null
    } else {
        json!(next)
    };
    envelope["coverage"] = json!(if next == count {
        "complete"
    } else {
        "continued"
    });
}
