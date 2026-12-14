//! Additive sort binding; all v1-v11 contract bytes remain frozen.
pub(crate) fn contract_bytes_v12() -> Vec<u8> {
    let mut bytes = super::advance_contract(
        crate::prelude::contract_bytes_v11(),
        super::SCHEMA_V11,
        super::SCHEMA_V12,
    )
    .into_bytes();
    bytes.extend_from_slice(b"operation core.vec.sort vec_sort <T>(own:Vec<T>)->own:Vec<T>\nrule sort Copy_scalars_only ascending numeric_char_bool floating_IEEE_total_order no_payload_clones no_capacity_change generation=next\n");
    bytes
}
pub(crate) fn digest_text_v12() -> String {
    super::contract_digest(&contract_bytes_v12())
}
