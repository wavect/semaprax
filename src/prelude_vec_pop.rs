//! Additive selective v21; programs without `vec_pop` keep exact old bytes.
pub(crate) fn contract_bytes() -> Vec<u8> {
    let mut bytes = super::advance_contract(
        crate::prelude::nested_vec::contract_bytes(),
        super::SCHEMA_V20,
        super::SCHEMA_V21,
    )
    .into_bytes();
    bytes.extend_from_slice(b"operation core.vec.pop vec_pop <T>(own:Vec<T>)->own:Vec<T>\nrule vec_pop T:not_Bytes last_element_dropped_exactly_once capacity_kept generation_advanced empty:Vec_code:2 failure_keeps_owner\nwasm_imports spx_vec_pop_v1\n");
    bytes
}
pub(crate) fn digest_text() -> String {
    super::contract_digest(&contract_bytes())
}
