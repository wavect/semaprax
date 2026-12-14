//! Selective literal-root contract: old programs keep their prior prelude bytes.
pub(crate) fn contract_bytes() -> Vec<u8> {
    let mut bytes = super::advance_contract(
        crate::prelude::sort_keys::contract_bytes(),
        super::SCHEMA_V15,
        super::SCHEMA_V16,
    )
    .into_bytes();
    bytes.extend_from_slice(b"rule static_borrowed_utf8.v1 explicit_adjacent_str_literal decoded_pool_bytes:65536 exact_source_expression_module_revision immutable_nonowning_root local_alias_synchronous_borrow_only no_borrow_result_or_storage no_foreign_input_discount no_runtime_authority
");
    bytes
}
pub(crate) fn digest_text() -> String {
    super::contract_digest(&contract_bytes())
}
