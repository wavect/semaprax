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

// V33 groups the V29 variable-length integers by decimal width and then
// by byte position. The continuation bits select the next column's rows.
pub(super) fn expand_delta_columns(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v33 delta column";
    require!(raw.len() <= length, "v33 packed bound");
    let split = raw.iter().position(|&b| b == 11).ok_or(INVALID)?;
    let frame = &raw[..split];
    require!(!frame.contains(&0), "v33 frame");
    let widths: Vec<_> = frame
        .iter()
        .copied()
        .filter(|b| (5..=8).contains(b))
        .collect();
    let mut at = split + 1;
    require!(
        !widths.is_empty() && widths.len() < raw.len() - at,
        "v33 delta count"
    );
    let mut values = vec![[0u8; 3]; widths.len()];
    for width in 5..=8 {
        for part in 0..3 {
            for (&marker, value) in widths.iter().zip(&mut values) {
                if marker != width || (part > 0 && value[part - 1] < 128) {
                    continue;
                }
                let byte = *raw.get(at).ok_or(INVALID)?;
                require!(part != 2 || byte < 128, "v33 long delta");
                value[part] = byte;
                at += 1;
            }
        }
    }
    require!(raw.get(at) == Some(&0), "v33 trailer boundary");
    let mut output = Vec::with_capacity(raw.len());
    output.extend_from_slice(&raw[..=split]);
    for value in values {
        for byte in value {
            output.push(byte);
            if byte < 128 {
                break;
            }
        }
    }
    output.extend_from_slice(&raw[at..]);
    Ok(output)
}

#[test]
fn v33_restores_width_columns_without_reading_the_digest_trailer() {
    let columns =
        b"[\x06,\x05,\x08,\x05,\x07]\x0b\x02\x81\x03\x80\x01\x04\xff\x80\x01\0\x05\x0b\xff\0";
    let plain =
        b"[\x06,\x05,\x08,\x05,\x07]\x0b\x80\x01\x02\xff\x80\x01\x81\x03\x04\0\x05\x0b\xff\0";
    assert_eq!(expand_delta_columns(columns, plain.len()).unwrap(), plain);
    assert!(expand_delta_columns(columns, plain.len() - 1).is_err());
    for bad in [
        &b""[..],
        b"[]\x0b\0",
        b"[\x05]\x0b\x81\x81\x81\0",
        b"[\x05]\x0b\x81\0",
        b"[\x05]\x0b\x01\x01\0",
    ] {
        assert!(expand_delta_columns(bad, 1024).is_err());
    }
}

// V34 groups V31 strings by the preceding structural bytes, stably.
// The ordinal, delta and digest columns stay opaque.
pub(super) fn restore_string_order(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v34 string column";
    require!(raw.len() <= length, "v34 packed bound");
    let split = raw.iter().position(|&b| b == 11).ok_or(INVALID)?;
    let frame = &raw[..split];
    require!(!frame.contains(&0), "v34 frame");
    let mut order: Vec<_> = frame
        .iter()
        .enumerate()
        .filter_map(|(i, &b)| (b == b'"').then_some(i))
        .enumerate()
        .collect();
    require!(
        !order.is_empty() && order.len() <= raw.len() - split - 1,
        "v34 string count"
    );
    order.sort_by_key(|&(_, i)| &frame[i.saturating_sub(3)..i]);
    let mut strings = vec![&raw[..0]; order.len()];
    let mut tail = &raw[split + 1..];
    for (slot, _) in order {
        let end = tail.iter().position(|&b| b == b'"').ok_or(INVALID)?;
        let value = &tail[..=end];
        require!(
            !value.contains(&0) && !value.contains(&11),
            "v34 invalid column"
        );
        strings[slot] = value;
        tail = &tail[end + 1..];
    }
    let mut result = Vec::with_capacity(raw.len());
    result.extend_from_slice(&raw[..=split]);
    for value in strings {
        result.extend_from_slice(value);
    }
    result.extend_from_slice(tail);
    Ok(result)
}

#[test]
fn v34_groups_are_stable_and_leave_binary_trailers_untouched() {
    let packed = b"zzz\"aaa\"zzz\"\x0b\"first\"last\"\0\"\x0b\xff";
    let plain = b"zzz\"aaa\"zzz\"\x0bfirst\"\"last\"\0\"\x0b\xff";
    assert_eq!(restore_string_order(packed, packed.len()).unwrap(), plain);
    assert!(restore_string_order(packed, packed.len() - 1).is_err());
    for bad in [b"".as_slice(), b"\"\x0b", b"\"\x0b\0\"", b"\"\x0b\x0b\""] {
        assert!(restore_string_order(bad, 1024).is_err());
    }
}
