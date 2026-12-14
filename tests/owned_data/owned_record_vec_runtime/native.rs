//! Native C11 O0/O2 execution and settlement probe for the SPX-AI-019
//! owned-record collection profile (SPX-AI-020, issue #119).
//!
//! Every case compiles the emitted C with `-Wall -Wextra -Werror`, runs the
//! program four times in one process, and checks three things the interpreter
//! cannot: the published value or selected status, that no heap allocation the
//! generated code made is still live, and that no `vec` authority entry is
//! still live. That is the physical settlement evidence this issue asks for.
use crate::settlement::{self, Carrier};
use semaprax::codegen;
/// `refusal_mode` injects a failing allocator at exactly one site:
/// `carrier` refuses the element array, `payload` refuses every `Bytes` leaf.
pub(super) fn run_native(
    source: &str,
    expected_domain: &str,
    expected_code: u32,
    expected_value: i64,
    refusal_mode: &str,
) {
    let parsed = semaprax::check(source, "owned-record-vec-native.spx").unwrap();
    let generated = codegen::emit_c(&parsed).unwrap();
    assert!(
        generated.contains("spx_vec_record_with_capacity"),
        "the record carrier runtime must be emitted"
    );
    if source.contains("iter_next<Line>") {
        assert!(
            generated.contains("spx_iter_record_next"),
            "record traversal must use the authenticated record iterator runtime"
        );
    }
    // The profile admits no `get`, so no element is ever copied back out.
    assert!(
        !settlement::compact(&generated).contains("spx_vec_get(spx_ctx,&"),
        "an owned record element must never be read out by value"
    );
    let refuse = match refusal_mode {
        "carrier" => "spx_vec_record_with_capacity",
        "payload" => "spx_bytes_zeroed",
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
