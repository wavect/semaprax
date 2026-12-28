//! Every engine's own text states the limits of this module.
use super::{element_limit, MAX_CAPACITY, SCALAR_LIMIT, TEXT_LIMIT};

const NATIVE_VEC: &str = include_str!("../codegen/native_vec.rs");
const NATIVE_OWNED: &str = include_str!("../codegen/native_vec/owned_payload.rs");
const NATIVE_LEAF: &str = include_str!("../codegen/native_vec/owned_leaf.c");
const WEB_MODULE: &str = include_str!("../wasm/aggregate/vec_memory.txt");
const WEB_LEAVES: &str = include_str!("../wasm/aggregate/leaf_memory.txt");
const WEB_TEXTS: &str = include_str!("../wasm/aggregate/text_memory.js");
const WEB_HOST: &str = include_str!("../wasm/owned_vec_runtime.js");
const NATIVE_REASONS: &str = include_str!("../codegen/native_scalar_runtime/public_failure.c");
const REASONS: &str = include_str!("../cli_driver/source_execution/status_meaning.rs");

#[test]
fn every_engine_states_the_same_limits() {
    let (bytes, scalars, texts) = (MAX_CAPACITY, SCALAR_LIMIT, TEXT_LIMIT);
    let scalar_macro = format!("#define SPX_VEC_MAX_CAPACITY UINT64_C({scalars})");
    let reason = format!("{scalars} scalars, {texts} texts or {bytes} byte strings or rows");
    for (text, stated) in [
        (NATIVE_VEC, scalar_macro.clone()),
        (NATIVE_OWNED, scalar_macro),
        (
            NATIVE_OWNED,
            format!("#define SPX_VEC_BYTES_MAX_CAPACITY UINT64_C({bytes})"),
        ),
        (
            NATIVE_LEAF,
            format!("texts ? {scalars} : {bytes}, carriers = texts ? {texts} : {bytes}"),
        ),
        (WEB_MODULE, format!("const MOST_ELEMENTS {scalars}\n")),
        (
            WEB_LEAVES,
            format!("const MOST_TEXTS {texts}\nconst MOST_BYTES {bytes}\n"),
        ),
        (WEB_TEXTS, format!("capacity <= {scalars} ")),
        (WEB_TEXTS, format!("capacity <= {texts})")),
        (
            WEB_HOST,
            format!("MAX_CAPACITY = {bytes}n, SCALAR_LIMIT = {scalars}n, TEXT_LIMIT = {texts}n;"),
        ),
        (NATIVE_REASONS, reason.clone()),
        (REASONS, reason),
    ] {
        assert_eq!(text.matches(&stated).count(), 1, "{stated}");
    }
}

#[test]
fn a_record_shares_the_limit_among_its_fields() {
    for (scalars, texts, limit) in [
        (1, 0, 16_777_216),
        (3, 0, 5_592_405),
        (8, 0, 2_097_152),
        (0, 1, 1_048_576),
        (1, 2, 524_288),
        (7, 1, 1_048_576),
    ] {
        assert_eq!(element_limit(scalars, texts), limit, "{scalars} {texts}");
    }
}
