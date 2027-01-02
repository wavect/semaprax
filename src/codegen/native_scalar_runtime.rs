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

mod plain;

pub(super) enum ScalarRuntime {
    Core,
    Public,
    Ordinary,
}

impl ScalarRuntime {
    pub(super) fn profile(ordinary: bool) -> Self {
        if ordinary {
            Self::Ordinary
        } else {
            Self::Public
        }
    }
}

// These programs can only report arithmetic or depth failures. Both
// branches return before spx_failure_meaning. Preserve the checked bodies,
// status recorder and diagnostics verbatim, omitting only the unreachable
// table and lookup and the two later cold/noinline optimization hints.
fn emit_plain(output: &mut impl super::COutput) {
    const COLD: &str = "static __attribute__((unused, cold, noinline)) spx_status_token ";
    const ORIGINAL: &str = "static __attribute__((unused)) spx_status_token ";
    const PUBLIC: &str = "static __attribute__((unused)) int spx_public_failure(";
    let (prefix, arithmetic) = NATIVE_SCALAR_CORE_C
        .split_once(COLD)
        .expect("arithmetic recorder");
    let (arithmetic, depth) = arithmetic.split_once(COLD).expect("depth recorder");
    assert!(arithmetic.starts_with("spx_rt_arithmetic_failure("));
    assert!(depth.starts_with("spx_rt_call_depth_failure("));
    let (_, public) = NATIVE_SCALAR_RUNTIME_C
        .strip_prefix(NATIVE_SCALAR_CORE_C)
        .expect("shared scalar core")
        .split_once(PUBLIC)
        .expect("public failure");
    let (checked, rest) = public
        .split_once(
            r#"    const char *meaning = spx_failure_meaning(status->domain_id, status->code);
    if (meaning != NULL) {
        fprintf(stderr, "error: %s\n", meaning);
    }
"#,
        )
        .expect("operation meaning");
    output.push_fragments(&[
        prefix, ORIGINAL, arithmetic, ORIGINAL, depth, PUBLIC, checked, rest,
    ]);
}

/// The refused declaration travels in the detail of its own status token. The
/// status stays as it is, and another invocation has another token.
const DEPTH_SITE_C: &str = r#"static __attribute__((unused, cold, noinline)) spx_status_token spx_rt_call_depth_site(
    struct spx_context *spx_ctx, const char *function, const char *site
) {
    spx_status_token token = spx_rt_call_depth_failure(spx_ctx);
    struct spx_status_detail detail = {
        .failure_kind = "call_depth",
        .failure_function = function,
        .failure_expression = site,
        .failure_operation = NULL,
        .failure_arguments = {0}
    };
    if (!spx_status_attach_detail(spx_ctx, token, detail)) {
        spx_runtime_invariant_failure("call-depth status detail attachment");
    }
    return token;
}

"#;

/// The C statement that selects the call-depth status at the entry of `function`.
pub(super) fn depth_refusal(function: &crate::hir::ResolvedFunction) -> String {
    use super::native_emit::uncapped_c_string as c_string;
    match crate::depth_site::native_site(function) {
        None => "spx_status = spx_rt_call_depth_failure(spx_ctx);".to_owned(),
        Some((id, text)) => format!(
            "spx_status = spx_rt_call_depth_site(spx_ctx, \"{}\", \"{}\");",
            c_string(&id),
            c_string(&text)
        ),
    }
}

const DEPTH_REPORT: &str = "            (unsigned int)SPX_MAX_CALL_DEPTH\n        );\n";
const DEPTH_SITE_REPORT: &str = r#"            (unsigned int)SPX_MAX_CALL_DEPTH
        );
        if (detail != NULL && detail->failure_expression != NULL) {
            fprintf(stderr, "%s\n", detail->failure_expression);
        }
"#;

pub(super) fn emit(
    output: &mut impl super::COutput,
    program: &crate::hir::ResolvedProgram,
    runtime: ScalarRuntime,
    loops: bool,
) {
    if !crate::depth_site::active() {
        emit_runtime(output, program, runtime, loops);
        return;
    }
    let public = !matches!(runtime, ScalarRuntime::Core);
    let mut text = String::new();
    emit_runtime(&mut text, program, runtime, loops);
    assert_eq!(text.matches(DEPTH_REPORT).count(), usize::from(public));
    output.push_str(&text.replacen(DEPTH_REPORT, DEPTH_SITE_REPORT, 1));
    output.push_str(DEPTH_SITE_C);
}

// Ordinary loops can execute the same checked operation many times. Expose
// the nonzero failure invariant to the inliner without changing the recorder,
// the shared callable runtime or any code on the successful arithmetic path.
fn emit_runtime(
    output: &mut impl super::COutput,
    program: &crate::hir::ResolvedProgram,
    runtime: ScalarRuntime,
    loops: bool,
) {
    if matches!(runtime, ScalarRuntime::Core) {
        output.push_str(NATIVE_SCALAR_CORE_C);
        return;
    }
    if !loops {
        if matches!(runtime, ScalarRuntime::Ordinary) && plain::eligible(program) {
            emit_plain(output);
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{codegen, hir, parse};

    #[test]
    fn plain_scalar_runtime_preserves_checked_code_and_refuses_other_profiles() {
        let source = |body: &str| parse(&format!("module scalar; {body}"), "scalar.spx").unwrap();
        let pure = source(
            r#"
            @id("ratio") fn ratio(n:i64)->i64 { 7 / n }
            @id("entry") fn main()->i64 { ratio(0) }
        "#,
        );
        let unit = codegen::emit_c(&pure).unwrap();
        let mut plain = String::new();
        emit_plain(&mut plain);
        assert!(unit.contains(&plain));
        assert!(!unit.contains("spx_failure_meaning"));
        assert!(!unit.contains("unused, cold, noinline"));
        assert!(unit.contains("SEMAPRAX checked arithmetic failure"));
        assert!(unit.contains("SEMAPRAX runtime failure: call depth exceeded"));
        let mut program = hir::resolve(&pure).unwrap();
        assert_eq!(unit, codegen::emit_hir_c(&program).unwrap());
        for (profile, expected) in [
            (ScalarRuntime::Public, NATIVE_SCALAR_RUNTIME_C),
            (ScalarRuntime::Core, NATIVE_SCALAR_CORE_C),
        ] {
            let mut out = String::new();
            emit(&mut out, &program, profile, false);
            assert_eq!(out, expected);
        }
        // The selector is downstream of validation, even for an otherwise
        // eligible scalar program whose entry declaration has been forged.
        program.entrypoint = program.types[0].id.clone();
        assert_eq!(codegen::emit_hir_c(&program).unwrap_err().code, "SPX-H006");

        for body in [
            r#"@id("convert") fn narrow(n:i64)->i64 { n as u8 as i64 }
               @id("entry") fn main()->i64 { narrow(256) }"#,
            r#"@id("again") fn again(n:i64)->i64 { again(n) + 1 }
               @id("entry") fn main()->i64 { again(1) }"#,
            r#"@id("entry") fn main()->i64 requires false { 42 }"#,
            r#"@id("first") fn first()->i64 { 42 }
               @id("second") fn second()->bool { false }
               @id("entry") fn main()->i64 { first() }"#,
        ] {
            let c = codegen::emit_c(&source(body)).unwrap();
            assert!(c.contains(NATIVE_SCALAR_RUNTIME_C), "{body}");
        }
    }
}
