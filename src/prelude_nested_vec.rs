//! Additive selective v20; programs without nested vectors keep exact old bytes.
pub(crate) fn contract_bytes() -> Vec<u8> {
    let mut bytes = super::advance_contract(
        crate::prelude::field_update::contract_bytes(),
        super::SCHEMA_V19,
        super::SCHEMA_V20,
    )
    .into_bytes();
    bytes.extend_from_slice(b"rule nested_vec Vec<Vec<S>> S:Copy_scalar depth:2 row:one_owned_leaf capacity:8192 dropped_exactly_once no_row_borrow_escape no_sort\noperation core.vec.cell vec_cell <Vec<S>>(borrow:Vec<Vec<S>>,value:usize,value:usize)->value:S\noperation core.vec.row-len vec_row_len <Vec<S>>(borrow:Vec<Vec<S>>,value:usize)->value:usize\nrule nested_vec_reads row_before_column no_clone no_allocation no_renewal Vec_code:2\nrule nested_vec_clone_at fresh_row same_length same_capacity Vec_code:3\n");
    bytes
}
pub(crate) fn digest_text() -> String {
    super::contract_digest(&contract_bytes())
}
