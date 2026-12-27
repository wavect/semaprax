/// Status domain shared by native call-depth admission and public failure reporting.
pub(crate) const CALL_DEPTH_STATUS_DOMAIN: &str = "semaprax.runtime.v1";

macro_rules! scalar_core {
    () => {
        concat!(include_str!("native_scalar_runtime/core.c"), "\n")
    };
}

pub(super) const NATIVE_SCALAR_CORE_C: &str = scalar_core!();
pub(super) const NATIVE_SCALAR_RUNTIME_C: &str = concat!(
    scalar_core!(),
    include_str!("native_scalar_runtime/public_failure.c"),
    "\n",
);

// Ordinary loops can execute the same checked operation many times. Expose
// the nonzero failure invariant to the inliner without changing the recorder,
// the shared callable runtime or any code on the successful arithmetic path.
pub(super) fn emit(output: &mut impl super::COutput, omit_public_failure: bool, loops: bool) {
    if omit_public_failure {
        output.push_str(NATIVE_SCALAR_CORE_C);
        return;
    }
    if !loops {
        output.push_str(NATIVE_SCALAR_RUNTIME_C);
        return;
    }
    let mut rest = NATIVE_SCALAR_RUNTIME_C;
    let wrappers = [
        (
            "spx_rt_arithmetic_failure",
            r#"static inline __attribute__((unused)) spx_status_token spx_rt_arithmetic_failure(
    struct spx_context *spx_ctx, uint32_t code, const char *operation
) {
    spx_status_token token = spx_rt_arithmetic_failure_record(spx_ctx, code, operation);
    if (token == SPX_STATUS_SUCCESS) {
        spx_runtime_invariant_failure("success from arithmetic failure");
    }
    return token;
}

"#,
        ),
        (
            "spx_rt_call_depth_failure",
            r#"static inline __attribute__((unused)) spx_status_token spx_rt_call_depth_failure(
    struct spx_context *spx_ctx
) {
    spx_status_token token = spx_rt_call_depth_failure_record(spx_ctx);
    if (token == SPX_STATUS_SUCCESS) {
        spx_runtime_invariant_failure("success from call_depth failure");
    }
    return token;
}

"#,
        ),
    ];
    // One bounded append, as for the original runtime. Keep the final
    // suffix and all unmodified template bytes borrowed.
    let mut parts = [""; 13];
    for ((name, wrapper), group) in wrappers.into_iter().zip(parts.chunks_exact_mut(6)) {
        // Both boundaries are fixed compiler-owned C, never source text.
        let (prefix, body) = rest.split_once(name).expect("scalar failure recorder");
        let (body, suffix) = body.split_once("\n}\n\n").expect("recorder body");
        group.copy_from_slice(&[prefix, name, "_record", body, "\n}\n\n", wrapper]);
        rest = suffix;
    }
    parts[12] = rest;
    output.push_fragments(&parts);
}
