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

// V32 packs 85 bits in thirteen printable JSON-safe digits. The leading
// digit counts trailing zero bits, so every byte string has one spelling.
pub(super) fn decode_base93(encoded: &str) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v32 canonical base93";
    fn digit(byte: u8) -> Result<u8, &'static str> {
        match byte {
            32..=33 => Ok(byte - 32),
            35..=91 => Ok(byte - 33),
            93..=126 => Ok(byte - 34),
            _ => Err(INVALID),
        }
    }
    let (&first, body) = encoded.as_bytes().split_first().ok_or(INVALID)?;
    let pad = usize::from(digit(first)?);
    if pad >= 85 || encoded.len() > super::PAGE_CAP || body.is_empty() || body.len() % 13 != 0 {
        return Err(INVALID);
    }
    let length = body.len() / 13 * 85 - pad;
    if length % 8 != 0 {
        return Err(INVALID);
    }
    let mut result = Vec::with_capacity(length / 8);
    let (mut value, mut bits) = (0_u128, 0_usize);
    for (index, group) in body.chunks_exact(13).enumerate() {
        let mut block = 0_u128;
        for &byte in group {
            block = block * 93 + u128::from(digit(byte)?);
        }
        let skip = if index + 1 == body.len() / 13 { pad } else { 0 };
        if block >= 1 << 85 || block & ((1 << skip) - 1) != 0 {
            return Err(INVALID);
        }
        value = (value << (85 - skip)) | (block >> skip);
        bits += 85 - skip;
        while bits >= 8 {
            bits -= 8;
            result.push((value >> bits) as u8);
        }
        value &= (1 << bits) - 1;
    }
    Ok(result)
}

#[test]
fn v32_requires_exact_blocks_and_zero_padding() {
    assert_eq!(decode_base93("o             ").unwrap(), [0]);
    assert_eq!(decode_base93("o~&8a!d|S[e_;|").unwrap(), [255]);
    assert_eq!(
        decode_base93("lJ_90%N[JH`*IXEvu8mBj{6SLmf").unwrap(),
        b"semaprax-v32"
    );
    for invalid in [
        "",
        "o",
        "o            ",
        "~             ",
        "              ",
        "o            !",
        "o~~~~~~~~~~~~~",
        "o            \\",
        "o            \"",
    ] {
        assert!(decode_base93(invalid).is_err());
    }
}
