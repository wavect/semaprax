//! Native O0/O2 settlement probe for the owned Bytes Box profile.
use crate::settlement::{self, Carrier};
use semaprax::codegen;

pub(super) fn run_native(
    source: &str,
    expected_status: u32,
    expected_value: i64,
    refuse_box: bool,
) {
    let parsed = semaprax::check(source, "owned-box-bytes-native.spx").unwrap();
    let generated = codegen::emit_c(&parsed).unwrap();
    assert_eq!(
        settlement::check_byte_copies(&generated)
            .matches("spx_bytes_v1*payload=(spx_bytes_v1*)malloc(sizeof(spx_bytes_v1));")
            .count(),
        1
    );
    let (domain, refuse) = if refuse_box {
        ("semaprax.box.v1", "spx_box_bytes_new")
    } else {
        ("semaprax.contract.v1", "")
    };
    settlement::check(
        &generated,
        Carrier::Box,
        domain,
        expected_status,
        expected_value,
        refuse,
    );
}
