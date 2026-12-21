//! Encode active data directly into the provider module in segment order.

use super::{bytes, i32_leb, u32_leb};

pub(super) fn append(module: &mut Vec<u8>, segments: &[(u32, &[u8])]) {
    // Calculate the section length using the same LEB encoders as emission.
    // The scratch buffer contains only one small integer at a time.
    let mut scratch = Vec::with_capacity(5);
    u32_leb(&mut scratch, segments.len() as u32);
    let mut length = scratch.len();
    for (offset, data) in segments {
        scratch.clear();
        i32_leb(&mut scratch, *offset as i32);
        length += 3 + scratch.len() + data.len(); // flag, const opcode, end
        scratch.clear();
        u32_leb(&mut scratch, data.len() as u32);
        length += scratch.len();
    }
    module.push(11);
    u32_leb(module, length as u32);
    u32_leb(module, segments.len() as u32);
    for (offset, data) in segments {
        module.push(0);
        module.push(0x41);
        i32_leb(module, *offset as i32);
        module.push(0x0b);
        bytes(module, data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Previous staged encoding, kept independent of the new length calculation.
    fn staged(segments: &[(u32, &[u8])]) -> Vec<u8> {
        let mut data = Vec::new();
        u32_leb(&mut data, segments.len() as u32);
        for (offset, payload) in segments {
            data.extend([0, 0x41]);
            i32_leb(&mut data, *offset as i32);
            data.push(0x0b);
            bytes(&mut data, payload);
        }
        let mut module = Vec::new();
        super::super::section(&mut module, 11, &data);
        module
    }

    #[test]
    fn direct_data_section_matches_staged_at_leb_boundaries() {
        for size in [0, 1, 63, 64, 127, 128, 16_383, 16_384] {
            let payload = vec![0xa5; size];
            for offset in [0, 63, 64, 127, 128, 8191, 8192, u32::MAX] {
                let segments = [(offset, payload.as_slice()), (0, &[][..])];
                let mut actual = Vec::new();
                append(&mut actual, &segments);
                assert_eq!(actual, staged(&segments), "size {size}, offset {offset}");
            }
        }
        for count in [0, 1, 127, 128] {
            let segments = vec![(0, &[][..]); count];
            let mut actual = Vec::new();
            append(&mut actual, &segments);
            assert_eq!(actual, staged(&segments), "count {count}");
        }
    }
}
