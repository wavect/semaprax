// V31 moves each quoted field after the first vertical-tab delimiter.
pub(super) fn expand_quoted_columns(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v31 quoted column";
    require!(raw.len() <= length, "v31 quoted column");
    let split = raw.iter().position(|&b| b == 11).ok_or(INVALID)?;
    require!(!raw[..split].contains(&0), "v31 quoted column");
    let count = raw[..split].iter().filter(|&&b| b == b'"').count();
    require!(count > 0, "v31 quoted column");
    let mut end = split + 1;
    for _ in 0..count {
        let size = raw[end..].iter().position(|&b| b == b'"').ok_or(INVALID)?;
        require!(
            !raw[end..end + size].iter().any(|&b| b == 0 || b == 11),
            "v31 invalid column"
        );
        end += size + 1;
    }
    let mut result = Vec::with_capacity(raw.len());
    let mut cursor = split + 1;
    for &byte in &raw[..split] {
        result.push(byte);
        if byte == b'"' {
            let size = raw[cursor..]
                .iter()
                .position(|&b| b == b'"')
                .ok_or(INVALID)?;
            result.extend_from_slice(&raw[cursor..cursor + size + 1]);
            cursor += size + 1;
        }
    }
    result.push(11);
    result.extend_from_slice(&raw[end..]);
    Ok(result)
}
