//! Native O0/O2 settlement probe for the owned Bytes Vec profile.
use crate::settlement::{self, Carrier};
use semaprax::codegen;

pub(crate) fn run_native(
    source: &str,
    expected_domain: &str,
    expected_code: u32,
    expected_value: i64,
    refusal_mode: &str,
) {
    let parsed = semaprax::check(source, "owned-vec-bytes-native.spx").unwrap();
    let generated = codegen::emit_c(&parsed).unwrap();
    assert!(generated.contains("spx_vec_bytes_with_capacity"));
    // Mixed programs may read scalar elements; only the owned tag must stay closed.
    assert!(!settlement::check_byte_copies(&generated)
        .split(';')
        .any(|statement| statement.contains("spx_vec_get(spx_ctx,&")
            && statement.contains("UINT32_C(9)")));
    let refuse = match refusal_mode {
        "allocation" => "spx_vec_bytes_with_capacity",
        "reserve" => "spx_vec_bytes_reserve_exact",
        "none" => "",
        other => panic!("unknown refusal mode {other}"),
    };
    settlement::check(
        &generated,
        Carrier::Vec,
        expected_domain,
        expected_code,
        expected_value,
        refuse,
    );
}
