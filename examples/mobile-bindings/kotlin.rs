//! Kotlin and JNI projection for the example's checked scalar exports.
use super::Export;
use std::fmt::Write;

pub(super) fn render(exports: &[Export]) -> (String, String) {
    let mut kt = String::from(
        "package dev.semaprax\n\nclass SemapraxFailure(val domain: Int, val code: Long) : Exception()\n\nobject Semaprax {\n",
    );
    let mut c = String::from(
        "#include <jni.h>\n#include <stdbool.h>\n#include <stdint.h>\n#include <string.h>\n#include \"semaprax.h\"\n\n",
    );
    c.push_str(
        "static jlong spx_pack(uint32_t domain, uint32_t code) {\n    uint64_t bits = ((uint64_t)domain << 32) | code;\n    jlong result;\n    memcpy(&result, &bits, sizeof(result));\n    return result;\n}\n\n",
    );
    for export in exports {
        let kotlin_params = export
            .params
            .iter()
            .enumerate()
            .map(|(i, b)| format!("p{i}: {}", if *b { "Boolean" } else { "Long" }))
            .collect::<Vec<_>>()
            .join(", ");
        let args = (0..export.params.len())
            .map(|i| format!("p{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let call_args = if args.is_empty() {
            "out".to_owned()
        } else {
            format!("{args}, out")
        };
        let result_type = if export.boolean { "Boolean" } else { "Long" };
        let value = if export.boolean {
            "out[0] != 0L"
        } else {
            "out[0]"
        };
        writeln!(
            kt,
            "    fun `{}`({kotlin_params}): {result_type} {{",
            export.name
        )
        .unwrap();
        writeln!(
            kt,
            "        val out = LongArray(1)\n        val status = {}({call_args})",
            export.symbol
        )
        .unwrap();
        kt.push_str("        if (status != 0L) throw SemapraxFailure((status ushr 32).toInt(), status and 0xffffffffL)\n");
        writeln!(kt, "        return {value}\n    }}").unwrap();
        let native_params = if kotlin_params.is_empty() {
            "out: LongArray".to_owned()
        } else {
            format!("{kotlin_params}, out: LongArray")
        };
        writeln!(
            kt,
            "    private external fun {}({native_params}): Long\n",
            export.symbol
        )
        .unwrap();

        let c_params = export
            .params
            .iter()
            .enumerate()
            .map(|(i, b)| format!(", {} p{i}", if *b { "jboolean" } else { "jlong" }))
            .collect::<String>();
        let c_args = export
            .params
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if *b {
                    format!("p{i} == JNI_TRUE")
                } else {
                    format!("(int64_t)p{i}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(c, "JNIEXPORT jlong JNICALL Java_dev_semaprax_Semaprax_{}(JNIEnv *env, jobject self{c_params}, jlongArray out) {{", export.symbol).unwrap();
        c.push_str("    (void)self;\n    if ((*env)->ExceptionCheck(env)) return 0;\n    if (out == NULL || (*env)->GetArrayLength(env, out) != 1) {\n        if (!(*env)->ExceptionCheck(env)) {\n            jclass error = (*env)->FindClass(env, \"java/lang/IllegalArgumentException\");\n            if (error != NULL) (*env)->ThrowNew(env, error, \"expected one output slot\");\n        }\n        return 0;\n    }\n    if ((*env)->ExceptionCheck(env)) return 0;\n");
        writeln!(c, "    SpxOutcome result = {}({c_args});", export.symbol).unwrap();
        c.push_str("    if (result.domain != 0 || result.code != 0) return spx_pack(result.domain, result.code);\n    jlong value = (jlong)result.value;\n    (*env)->SetLongArrayRegion(env, out, 0, 1, &value);\n    if ((*env)->ExceptionCheck(env)) return 0;\n    return 0;\n}\n\n");
    }
    kt.push_str("}\n");
    (kt, c)
}
