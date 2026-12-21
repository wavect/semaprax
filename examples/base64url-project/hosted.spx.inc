// Validate before consuming the caller's buffer; write only the prefix.
@id("base64url.decode_into")
fn decode_into(input: borrow Slice<u8>, output: own Bytes) -> Bytes
    requires status(input) == 0
    requires byte_len(bytes_as_slice(output)) >= usize_from_i64(decoded_len(input))
{
    let total = usize_from_i64(decoded_len(input));
    let mut at = 0usize;
    let mut decoded = output;
    while at < total {
        decoded = bytes_set(decoded, at, u8_from_i64(decoded_at(input, at)));
        at = at + 1usize;
        at < total
    }
    decoded
}
