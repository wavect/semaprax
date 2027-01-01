use crate::temp_dir::TempDir;
use std::path::Path;
use std::process::Command;

use semaprax::{codegen, parse};

const STATUS_MATRIX: &str = r#"
module test.native_status_abi;

@id("case.success")
fn success() -> i64 { 42 }

@id("case.requires")
fn requires_false() -> i64 requires false { 11 }

@id("case.ensures")
fn ensures_false() -> i64 ensures false { 12 }

@id("case.add")
fn add_overflow() -> i64 { 9223372036854775807 + 1 }

@id("case.sub")
fn sub_overflow() -> i64 { -9223372036854775807 - 2 }

@id("case.mul")
fn mul_overflow() -> i64 { 9223372036854775807 * 2 }

@id("case.div.zero")
fn division_by_zero() -> i64 { 7 / 0 }

@id("case.div.overflow")
fn division_overflow() -> i64 { (-9223372036854775807 - 1) / -1 }

@id("case.rem.zero")
fn remainder_by_zero() -> i64 { 7 % 0 }

@id("case.rem.overflow")
fn remainder_overflow() -> i64 { (-9223372036854775807 - 1) % -1 }

@id("case.neg")
fn negation_overflow() -> i64 { -(-9223372036854775807 - 1) }

@id("case.first")
fn first() -> i64 requires false { 1 }

@id("case.second")
fn second() -> i64 ensures false { 2 }

@id("case.sum")
fn sum(left: i64, right: i64) -> i64 { left + right }

@id("case.nested")
fn nested() -> i64 { sum(first(), second()) }

@id("case.step")
fn step(value: i64, deeper: bool) -> i64 {
    if deeper { sum(value, 1) } else { value * 2 }
}

@id("case.outer")
fn outer(value: i64, deeper: bool) -> i64 {
    let mut acc = value;
    let mut count = 0;
    while count < 2 {
        acc = step(acc, deeper);
        count = count + 1;
    }
    acc + 2
}

@id("app.main")
fn main() -> i64 { success() }
"#;

fn c_symbol(declaration_id: &str) -> String {
    let mut symbol = String::from("spx_decl_");
    for byte in declaration_id.bytes() {
        symbol.push_str(&format!("{byte:02x}"));
    }
    symbol
}

fn compiler_is_available() -> bool {
    Command::new("clang").arg("--version").output().is_ok()
}

fn native_newline() -> &'static str {
    if cfg!(windows) {
        "\r\n"
    } else {
        "\n"
    }
}

fn compile_and_run_entry_wrapper(source: &str, label: &str) -> std::process::Output {
    let program = parse(source, Path::new("native-entry-wrapper.spx")).unwrap();
    let generated = codegen::emit_c(&program).unwrap();
    let root = TempDir::new("native-wrapper");
    let source_path = root.join("probe.c");
    let executable_path = root.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&source_path, generated).unwrap();

    let compiled = Command::new("clang")
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"])
        .arg(&source_path)
        .arg("-o")
        .arg(&executable_path)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "generated {label} wrapper did not compile: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    Command::new(&executable_path).output().unwrap()
}

#[test]
fn native_entry_wrapper_preserves_contract_failure_compatibility() {
    if !compiler_is_available() {
        return;
    }

    let executed = compile_and_run_entry_wrapper(
        r#"
module test.native_requires_wrapper;
@id("app.main")
fn main() -> i64 requires false { 42 }
"#,
        "requires",
    );

    assert_eq!(executed.status.code(), Some(70));
    assert!(executed.stdout.is_empty());
    assert_eq!(
        String::from_utf8(executed.stderr).unwrap(),
        format!(
            "SEMAPRAX contract failure{}  contract: requires false in app.main{}  arguments: none{}",
            native_newline(),
            native_newline(),
            native_newline(),
        )
    );
}

#[test]
fn native_contract_failure_reports_source_clause_stable_id_and_arguments() {
    if !compiler_is_available() {
        return;
    }

    let executed = compile_and_run_entry_wrapper(
        r#"
module test.native_contract_detail;
@id("std.num.gcd")
fn gcd(left: i64, right: i64) -> i64
    requires left >= 0 && right >= 0
{ 0 }
@id("app.main")
fn main() -> i64 { gcd(-4, 6) }
"#,
        "contract-detail",
    );

    assert_eq!(executed.status.code(), Some(70));
    assert!(executed.stdout.is_empty());
    assert_eq!(
        String::from_utf8(executed.stderr).unwrap(),
        format!(
            "SEMAPRAX contract failure{}  contract: requires left >= 0 && right >= 0 in std.num.gcd{}  arguments: left = -4, right = 6{}",
            native_newline(),
            native_newline(),
            native_newline(),
        )
    );
}

#[test]
fn native_entry_wrapper_preserves_arithmetic_failure_compatibility() {
    if !compiler_is_available() {
        return;
    }

    let executed = compile_and_run_entry_wrapper(
        r#"
module test.native_division_wrapper;
@id("app.main")
fn main() -> i64 { 7 / 0 }
"#,
        "division",
    );

    assert_eq!(executed.status.code(), Some(71));
    assert!(executed.stdout.is_empty());
    assert_eq!(
        String::from_utf8(executed.stderr).unwrap(),
        format!(
            "SEMAPRAX checked arithmetic failure: invalid division{}",
            native_newline()
        )
    );
}

#[test]
fn native_status_arena_exhaustion_never_returns_a_language_token() {
    if !compiler_is_available() {
        return;
    }

    let source = r#"
module test.native_status_exhaustion;
@id("app.main")
fn main() -> i64 requires false { 42 }
"#;
    let program = parse(source, Path::new("native-status-exhaustion.spx")).unwrap();
    let generated = codegen::emit_c(&program).unwrap();
    let probe = format!(
        r#"
int main(void) {{
    struct spx_status_entry entries[UINT32_C(1)];
    struct spx_context context = {{0}};
    if (!spx_context_init(
        &context, UINT64_C(303), entries, UINT32_C(1), NULL, NULL, NULL
    )) return 80;

    spx_status_token occupied = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(
        &context,
        "test.prefilled.v1",
        UINT32_C(9),
        SPX_STATUS_CLASS_ADAPTER,
        SPX_RETRYABILITY_UNKNOWN,
        &occupied
    )) return 81;
    if (occupied != UINT32_C(1) || spx_status_resolve(&context, occupied) == NULL) return 82;

    int64_t result_out = -INT64_C(777777777777777777);
    spx_status_token returned = {main_symbol}(&context, &result_out);
    if (returned != SPX_STATUS_SUCCESS && spx_status_resolve(&context, returned) == NULL) {{
        fputs("generated function returned an unresolvable status token\n", stderr);
        return 83;
    }}
    fputs("generated function returned through the language status channel\n", stderr);
    return 84;
}}
"#,
        main_symbol = c_symbol("app.main"),
    );

    let root = TempDir::new("native-exhaustion");
    let source_path = root.join("probe.c");
    let executable_path = root.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&source_path, format!("{generated}\n{probe}")).unwrap();

    let compiled = Command::new("clang")
        .args([
            "-std=c11",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-DSPX_NO_ENTRY_WRAPPER",
        ])
        .arg(&source_path)
        .arg("-o")
        .arg(&executable_path)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "generated arena-exhaustion probe did not compile: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    let executed = Command::new(&executable_path).output().unwrap();
    assert!(!executed.status.success());
    assert!(executed.stdout.is_empty());
    assert_eq!(
        String::from_utf8(executed.stderr).unwrap(),
        format!(
            "SEMAPRAX native runtime invariant failure: status arena exhaustion{}",
            native_newline()
        )
    );
}

#[test]
fn native_scalar_status_out_abi_preserves_poison_and_exact_failures() {
    if !compiler_is_available() {
        return;
    }

    let program = parse(STATUS_MATRIX, Path::new("native-status-abi.spx")).unwrap();
    let generated = codegen::emit_c(&program).unwrap();
    for name in ["arithmetic", "call_depth"] {
        let guard = format!("spx_runtime_invariant_failure(\"success from {name} failure\");");
        assert_eq!(generated.matches(&guard).count(), 1);
    }
    let probe = format!(
        r#"
typedef spx_status_token (*spx_test_case)(struct spx_context *, int64_t *);

static int spx_test_success(spx_test_case test_case) {{
    struct spx_status_entry records[UINT32_C(2)];
    struct spx_context context = {{0}};
    if (!spx_context_init(
        &context, UINT64_C(101), records, UINT32_C(2), NULL, NULL, NULL
    )) return 10;
    int64_t result = -INT64_C(777777777777777777);
    spx_status_token token = test_case(&context, &result);
    if (token != SPX_STATUS_SUCCESS) return 11;
    if (result != INT64_C(42)) return 12;
    if (context.status_arena.length != UINT32_C(0)) return 13;
    if (spx_status_resolve(&context, token) != NULL) return 14;
    return 0;
}}

static int spx_test_failure(
    const char *label,
    spx_test_case test_case,
    const char *expected_domain,
    uint32_t expected_code,
    spx_status_class expected_class
) {{
    struct spx_status_entry records[UINT32_C(2)];
    struct spx_context context = {{0}};
    if (!spx_context_init(
        &context, UINT64_C(202), records, UINT32_C(2), NULL, NULL, NULL
    )) return 20;
    const int64_t poison = -INT64_C(777777777777777777);
    int64_t result = poison;
    spx_status_token token = test_case(&context, &result);
    if (token != UINT32_C(1)) {{ fprintf(stderr, "%s: token\n", label); return 21; }}
    if (result != poison) {{ fprintf(stderr, "%s: result_out\n", label); return 22; }}
    if (context.status_arena.length != UINT32_C(1)) {{
        fprintf(stderr, "%s: arena length\n", label);
        return 23;
    }}
    const struct spx_normalized_status *status = spx_status_resolve(&context, token);
    if (status == NULL) {{ fprintf(stderr, "%s: resolve\n", label); return 24; }}
    if (strcmp(status->schema, SPX_STATUS_SCHEMA_V1) != 0) {{
        fprintf(stderr, "%s: schema\n", label);
        return 25;
    }}
    if (strcmp(status->domain_id, expected_domain) != 0) {{
        fprintf(stderr, "%s: domain\n", label);
        return 26;
    }}
    if (status->code != expected_code) {{ fprintf(stderr, "%s: code\n", label); return 27; }}
    if (status->status_class != expected_class) {{
        fprintf(stderr, "%s: class\n", label);
        return 28;
    }}
    if (status->retryability != SPX_RETRYABILITY_FALSE) {{
        fprintf(stderr, "%s: retryability\n", label);
        return 29;
    }}
    return 0;
}}

/* Keep one live arena across four calls. Outer and step fit exactly.
   Entering sum must fail before its overflowing addition can execute. */
static int spx_test_reused_context(void) {{
    struct spx_status_entry records[3];
    struct spx_context context = {{0}};
    if (!spx_context_init(
        &context, UINT64_C(102), records, UINT32_C(3), NULL, NULL, NULL
    )) return 30;
    spx_status_token first = SPX_STATUS_SUCCESS;
    if (!spx_status_record_requires_false(&context, &first) || first != 1) return 31;
    const uint32_t depth = UINT32_C(254);
    context.call_depth = depth;
    const int64_t poison = -INT64_C(777777777777777777);
    int64_t result = poison;
    if ({outer}(&context, 10, false, &result) != SPX_STATUS_SUCCESS ||
        result != 42 || context.call_depth != depth || context.status_arena.length != 1) return 32;

    result = poison;
    spx_status_token overflow = {outer}(&context, INT64_MAX, false, &result);
    if (overflow != 2 || result != poison || context.call_depth != depth ||
        context.status_arena.length != 2) return 33;
    spx_status_token denied = {outer}(&context, INT64_MAX, true, &result);
    if (denied != 3 || result != poison || context.call_depth != depth ||
        context.status_arena.length != 3) return 34;
    if ({outer}(&context, 11, false, &result) != SPX_STATUS_SUCCESS ||
        result != 46 || context.call_depth != depth || context.status_arena.length != 3) return 35;

    const struct spx_normalized_status *status = spx_status_resolve(&context, first);
    if (!status || status->code != SPX_STATUS_CONTRACT_REQUIRES_FALSE ||
        strcmp(status->domain_id, "semaprax.contract.v1")) return 36;
    status = spx_status_resolve(&context, overflow);
    if (!status || status->code != SPX_STATUS_ARITHMETIC_MUL_OVERFLOW ||
        strcmp(status->domain_id, "semaprax.arithmetic.v1")) return 37;
    status = spx_status_resolve(&context, denied);
    if (!status || status->code != UINT32_C(1) || status->status_class != SPX_STATUS_CLASS_ADAPTER ||
        strcmp(status->domain_id, "semaprax.runtime.v1")) return 38;
    return 0;
}}

int main(void) {{
    int result = spx_test_reused_context();
    if (result != 0) return result;
    result = spx_test_success({success});
    if (result != 0) return result;

#define SPX_TEST_FAILURE(label, function, domain, code, status_class) \
    do {{ \
        result = spx_test_failure(label, function, domain, code, status_class); \
        if (result != 0) return result; \
    }} while (false)

    SPX_TEST_FAILURE(
        "requires", {requires}, "semaprax.contract.v1",
        SPX_STATUS_CONTRACT_REQUIRES_FALSE, SPX_STATUS_CLASS_CONTRACT
    );
    SPX_TEST_FAILURE(
        "ensures", {ensures}, "semaprax.contract.v1",
        SPX_STATUS_CONTRACT_ENSURES_FALSE, SPX_STATUS_CLASS_CONTRACT
    );
    SPX_TEST_FAILURE(
        "add", {add}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_ADD_OVERFLOW, SPX_STATUS_CLASS_ARITHMETIC
    );
    SPX_TEST_FAILURE(
        "sub", {sub}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_SUB_OVERFLOW, SPX_STATUS_CLASS_ARITHMETIC
    );
    SPX_TEST_FAILURE(
        "mul", {mul}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_MUL_OVERFLOW, SPX_STATUS_CLASS_ARITHMETIC
    );
    SPX_TEST_FAILURE(
        "division by zero", {div_zero}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_DIVISION_BY_ZERO, SPX_STATUS_CLASS_ARITHMETIC
    );
    SPX_TEST_FAILURE(
        "division overflow", {div_overflow}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_DIVISION_OVERFLOW, SPX_STATUS_CLASS_ARITHMETIC
    );
    SPX_TEST_FAILURE(
        "remainder by zero", {rem_zero}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_REMAINDER_BY_ZERO, SPX_STATUS_CLASS_ARITHMETIC
    );
    SPX_TEST_FAILURE(
        "remainder overflow", {rem_overflow}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_REMAINDER_OVERFLOW, SPX_STATUS_CLASS_ARITHMETIC
    );
    SPX_TEST_FAILURE(
        "negation overflow", {neg}, "semaprax.arithmetic.v1",
        SPX_STATUS_ARITHMETIC_NEGATION_OVERFLOW, SPX_STATUS_CLASS_ARITHMETIC
    );

    /* The first argument fails. A propagated token must not be re-recorded,
       and the second argument must not execute. Arena length one proves both. */
    SPX_TEST_FAILURE(
        "nested left-to-right", {nested}, "semaprax.contract.v1",
        SPX_STATUS_CONTRACT_REQUIRES_FALSE, SPX_STATUS_CLASS_CONTRACT
    );
    return 0;
}}
"#,
        success = c_symbol("case.success"),
        requires = c_symbol("case.requires"),
        ensures = c_symbol("case.ensures"),
        add = c_symbol("case.add"),
        sub = c_symbol("case.sub"),
        mul = c_symbol("case.mul"),
        div_zero = c_symbol("case.div.zero"),
        div_overflow = c_symbol("case.div.overflow"),
        rem_zero = c_symbol("case.rem.zero"),
        rem_overflow = c_symbol("case.rem.overflow"),
        neg = c_symbol("case.neg"),
        nested = c_symbol("case.nested"),
        outer = c_symbol("case.outer"),
    );

    let root = TempDir::new("native-status");
    let source_path = root.join("probe.c");
    std::fs::write(&source_path, format!("{generated}\n{probe}")).unwrap();

    let mut configurations = vec![("o0", vec!["-O0"]), ("o2", vec!["-O2"])];
    if cfg!(unix) {
        configurations.push((
            "sanitized",
            vec![
                "-O1",
                "-fno-omit-frame-pointer",
                "-fsanitize=address,undefined",
            ],
        ));
    }
    for (label, flags) in configurations {
        let executable_path = root.join(format!("probe-{label}{}", std::env::consts::EXE_SUFFIX));
        let compiled = Command::new("clang")
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-DSPX_NO_ENTRY_WRAPPER",
            ])
            .args(flags)
            .arg(&source_path)
            .arg("-o")
            .arg(&executable_path)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "generated status/out C did not compile for {label}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );

        let executed = Command::new(&executable_path).output().unwrap();
        assert!(
            executed.status.success(),
            "native status/out {label} probe failed with {:?}: {}",
            executed.status.code(),
            String::from_utf8_lossy(&executed.stderr)
        );
    }
}

#[test]
fn native_resource_execution_remains_fail_closed_until_cleanup_lowering() {
    let source = r#"
module test.native_resource_gate;
@id("resource.handle")
resource Handle {
    @id("resource.handle.drop")
    drop trivial;
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let program = parse(source, Path::new("native-resource-gate.spx")).unwrap();
    let diagnostic = codegen::emit_c(&program).unwrap_err();

    assert_eq!(diagnostic.code, "SPX-B104");
    assert_eq!(
        diagnostic.message,
        "resource `Handle` cannot be in a native build"
    );
}

#[test]
fn loop_guards_match_complete_measured_translation_units() {
    use sha2::{Digest, Sha256};

    fn assert_identity(bytes: &[u8], row: &serde_json::Value) {
        let digest = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(row["sha256"], digest);
        assert_eq!(row["size"], bytes.len());
    }

    let receipt: serde_json::Value = serde_json::from_str(include_str!(
        "../../benchmarks/bend2-law-v1/evidence/reachable-cross-v1.json"
    ))
    .unwrap();
    let words: serde_json::Value = serde_json::from_str(include_str!(
        "../../benchmarks/bend2-law-v1/evidence/word-comparison-v1.json"
    ))
    .unwrap();
    let scoped: serde_json::Value = serde_json::from_str(include_str!(
        "../../benchmarks/bend2-law-v1/evidence/scoped-iterations-v1.json"
    ))
    .unwrap();

    // #3501/#3502 changed the standalone pair runtime after the guard
    // measurements. Authenticate the entire newer unit before reversing
    // those additions for the earlier, independently pinned digest.
    fn before_scoped_worker(unit: &str) -> String {
        let mut lines = unit.split_inclusive('\n');
        let mut prior = String::new();
        let mut blocks = 0;
        while let Some(line) = lines.next() {
            match line {
                "#if !defined(SPX_NO_ENTRY_WRAPPER) && (defined(__unix__) || defined(__APPLE__)) && !defined(_WIN32)\n"
                | "#ifdef SPX_PAIR_SCOPE\n" => {
                    blocks += 1;
                    assert!(lines.by_ref().any(|s| s == "#endif\n"));
                }
                "        bool started;\n" | "        if (started) {\n" => {}
                "        started = pthread_create(&worker, NULL, spx_pair_worker, &job) == 0;\n" => {
                    prior.push_str("        if (pthread_create(&worker, NULL, spx_pair_worker, &job) == 0) {\n");
                }
                "            /* A left failure cannot release the right call's stack slot. */\n" => {
                    prior.push_str("            /* A live worker owns the stack slot until this exact join. */\n");
                }
                _ => prior.push_str(line),
            }
        }
        assert_eq!(blocks, 8);
        prior
    }

    fn original_unit(unit: &str) -> String {
        let start = "    for (;;) {\n        {\n";
        let middle = "        }\n        {\n";
        let end = "        }\n    }\n";
        assert_eq!(
            unit.matches(start).count(),
            1,
            "expected one scoped application loop"
        );
        let (prefix, rest) = unit.split_once(start).unwrap();
        let (first, rest) = rest.split_once(middle).expect("missing sibling scopes");
        let (second, suffix) = rest.split_once(end).expect("missing loop end");
        assert!(!first.is_empty());
        assert_eq!(first, second, "loop iterations must be byte-identical");
        assert!(!second.contains(middle), "unexpected third sibling scope");
        format!("{prefix}    for (;;) {{\n{first}    }}\n{suffix}")
    }

    for (stem, source) in [
        (
            "plain",
            include_str!("../../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/plain.spx"),
        ),
        (
            "pair",
            include_str!("../../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/pair.spx"),
        ),
        (
            "plain-mask",
            include_str!("../../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/plain-mask.spx"),
        ),
        (
            "pair-mask",
            include_str!("../../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/pair-mask.spx"),
        ),
        (
            "plain-word",
            include_str!("../../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/plain-word.spx"),
        ),
        (
            "pair-word",
            include_str!("../../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/pair-word.spx"),
        ),
    ] {
        let name = format!("{stem}.spx");
        let ast_name = name
            .replace("-mask.spx", ".spx")
            .replace("-word.spx", ".spx");
        let ast = parse(source, Path::new(&ast_name)).unwrap();
        let unit = codegen::emit_c(&ast).unwrap();
        let original = original_unit(&unit);
        if stem.ends_with("-word") {
            let row = &words["arms"][&name];
            let base = stem.strip_suffix("-word").unwrap();
            assert_identity(source.as_bytes(), &row["source"]);
            assert_identity(original.as_bytes(), &row["translation_unit"]);
            assert_identity(
                source.as_bytes(),
                &scoped["arms"][format!("{base}-duplicated")]["source"],
            );
            assert_identity(
                unit.as_bytes(),
                &scoped["arms"][format!("{base}-duplicated")]["translation_unit"],
            );
        } else {
            let arms = &receipt["arms"];
            let guarded = &arms[format!("{stem}-guard.spx")];
            assert_identity(source.as_bytes(), &arms[&name]["source"]);
            assert_identity(source.as_bytes(), &guarded["source"]);
            let historical = match stem {
                "pair" | "pair-mask" => {
                    let current = if stem == "pair" {
                        serde_json::json!({
                            "size": 46690,
                            "sha256": "95ff60d61091f3546199a28e8ef760186c70a1a7fc6b435f697eab3d73aceb5c"
                        })
                    } else {
                        words["arms"][&name]["translation_unit"].clone()
                    };
                    assert_identity(original.as_bytes(), &current);
                    before_scoped_worker(&original)
                }
                _ => original,
            };
            assert_identity(historical.as_bytes(), &guarded["translation_unit"]);
        }
    }

    // These scalar loops are outside the scoped two-iteration shape.
    for body in [
        "while remaining > 0 { remaining = remaining + 1; acc = step(remaining, acc); }",
        "while remaining > 0 { remaining = remaining - 1; acc = step(remaining, acc); extra = extra + 1; }",
        "while remaining > 0 { remaining = remaining - 1; acc = acc + remaining; }",
    ] {
        let source = format!(r#"module control;
@id("control.step") fn step(n: i64, acc: i64) -> i64 {{ n + acc }}
@id("control.walk") fn walk(count: i64) -> i64 {{
    let mut remaining = count;
    let mut acc = 0;
    let mut extra = 0;
    {body}
    acc + extra
}}
@id("app.main") fn main() -> i64 {{ walk(0) }}
"#);
        let ast = parse(&source, Path::new("ineligible.spx")).unwrap();
        let unit = codegen::emit_c(&ast).unwrap();
        assert!(!unit.contains("    for (;;) {\n        {\n"), "unexpected paired scope: {body}");
    }
}

#[test]
fn checked_affine_countdown_emits_guard_and_checked_fallback() {
    use semaprax::{codegen, parse};
    use std::path::Path;

    for source in [
        include_str!("../../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx"),
        include_str!("../../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/pair.spx"),
    ] {
        let program = parse(source, Path::new("fold.spx")).unwrap();
        let c = codegen::emit_c(&program).unwrap();
        assert_eq!(c.matches("/* checked affine countdown */").count(), 1);
        assert!(c.contains("spx_ctx->trace == NULL && spx_local_1 == INT64_C(12000000)"));
        assert!(c.contains("UINT64_C(2087100417) * (uint64_t)spx_local_0 + UINT64_C(4161258112)"));
        assert!(
            c.contains("spx_status = spx_rt_mul(spx_ctx, spx_internal_6, INT64_C(31),"),
            "checked fallback missing"
        );
    }
}

#[test]
fn checked_affine_countdown_refuses_unmatched_shapes_and_profiles() {
    use semaprax::{codegen, parse};
    use std::path::Path;

    let source = include_str!("../../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx");
    let path = Path::new("fold.spx");
    for changed in [
        source.replace("acc * 31", "acc * 2147483649"),
        source.replace("count = 12000000", "count = 16777217"),
        source.replace("count = count - 1", "count = count - 2"),
        source.replace("acc * 31 + count", "acc * 31 + seed"),
        source.replace("acc * 31 + count", "acc * 31 + count + seed"),
        source.replace(
            "acc = (acc * 31 + count) % 4294967296;",
            "acc = (acc * 31 + count) % 4294967296; count = count - 1;",
        ),
        source.replace("acc * 31", "step(acc)")
            + "\n@id(\"folds.step\") fn step(x: i64) -> i64 { x * 31 }\n",
    ] {
        assert_ne!(changed, source);
        let program = parse(&changed, path).unwrap();
        let c = codegen::emit_c(&program).unwrap();
        assert!(!c.contains("/* checked affine countdown */"), "{changed}");
    }
    let transcript = source
        .replace(
            "module folds;",
            "module folds;\npermit { process.stdout.write }",
        )
        .replace(
            "fn main() -> i64 {",
            "fn main() -> i64 uses { process.stdout.write } {\n    println(\"ok\");",
        );
    let program = parse(&transcript, path).unwrap();
    let c = codegen::emit_c_with_stdout_transcript(&program).unwrap();
    assert!(!c.contains("/* checked affine countdown */"));
}

#[test]
fn contracted_affine_countdown_keeps_checks() {
    use semaprax::{codegen, parse};
    use std::path::Path;

    let source = include_str!("../../scripts/graph_review/contracted-fold.spx");
    let program = parse(source, Path::new("contracted-fold.spx")).unwrap();
    let c = codegen::emit_c(&program).unwrap();
    assert_affine_contract_order(&c);
}

fn assert_affine_contract_order(c: &str) {
    let marker = "/* checked affine countdown */";
    assert_eq!(c.matches(marker).count(), 1);
    let shortcut = c.find(marker).unwrap();
    let signature = "spx_decl_666f6c64732e666f6c64(struct spx_context *spx_ctx, int64_t spx_param_0, int64_t *spx_result_out) {";
    let start = c[..shortcut]
        .rfind(signature)
        .expect("fold function definition");
    let body = c[start..].split_once("\n}").unwrap().0;
    let requires = body.find("spx_rt_contract_with_arguments(spx_ctx, SPX_STATUS_CONTRACT_REQUIRES_FALSE, \"requires\"").expect("requires failure");
    let shortcut = body.find(marker).unwrap();
    let fallback = body[shortcut..]
        .find("spx_status = spx_rt_mul(spx_ctx,")
        .expect("checked fallback")
        + shortcut;
    let ensures = body[fallback..].find("spx_rt_contract_with_arguments(spx_ctx, SPX_STATUS_CONTRACT_ENSURES_FALSE, \"ensures\"").expect("ensures failure") + fallback;
    let result = body[ensures..]
        .find("*spx_result_out =")
        .expect("result publication")
        + ensures;
    assert!(requires < shortcut && shortcut < fallback && fallback < ensures && ensures < result);
}

#[test]
fn wide_affine_countdown_keeps_checked_fallback() {
    use semaprax::{codegen, parse};
    use std::path::Path;

    let plain = include_str!("../../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx");
    let wide = plain.replace("4294967296", "281474976710597");
    let program = parse(&wide, Path::new("wide-fold.spx")).unwrap();
    let c = codegen::emit_c(&program).unwrap();
    let start = c
        .find("/* checked affine countdown */")
        .expect("wide shortcut");
    let fallback = c[start..]
        .find("spx_status = spx_rt_mul(spx_ctx,")
        .expect("checked fallback")
        + start;
    let shortcut = &c[start..fallback];
    assert!(shortcut.contains("spx_ctx->trace == NULL"));
    assert!(shortcut.contains("spx_local_1 == INT64_C(12000000)"));
    assert!(shortcut.contains("spx_local_0 >= 0"));
    assert!(shortcut.contains("spx_local_0 < INT64_C(281474976710597)"));
    assert!(shortcut.contains("/* wide affine product */"));
    assert!(!shortcut.contains("__int128"));

    let narrow = codegen::emit_c(&parse(plain, Path::new("narrow-fold.spx")).unwrap()).unwrap();
    assert!(narrow.contains("/* checked affine countdown */"));
    assert!(!narrow.contains("/* wide affine product */"));

    // Even the largest reduced accumulator can overflow a single checked step.
    let modulus: u128 = 297528130221121801;
    assert!((modulus - 1) * 31 + 11999999 > i64::MAX as u128);
    let unsafe_step = plain.replace("4294967296", &modulus.to_string());
    let c = codegen::emit_c(&parse(&unsafe_step, Path::new("unsafe-fold.spx")).unwrap()).unwrap();
    assert!(!c.contains("/* checked affine countdown */"));
    assert!(c.contains("spx_status = spx_rt_mul(spx_ctx,"));

    let contracted = include_str!("../../scripts/graph_review/contracted-fold.spx")
        .replace("4294967296", "281474976710597");
    let c =
        codegen::emit_c(&parse(&contracted, Path::new("wide-contracted.spx")).unwrap()).unwrap();
    assert!(c.contains("/* wide affine product */"));
    assert_affine_contract_order(&c);
}

#[test]
fn fixed_increment_countdown_keeps_checked_fallback() {
    use semaprax::{codegen, parse};
    use std::path::Path;

    let plain = include_str!("../../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx");
    let path = Path::new("fixed-fold.spx");
    let fixed = plain
        .replace("4294967296", "8796093022151")
        .replace("acc * 31 + count", "acc * 31 + 17");
    let emit = |source: &str| codegen::emit_c(&parse(source, path).unwrap()).unwrap();
    let c = emit(&fixed);
    let start = c
        .find("/* checked affine countdown */")
        .expect("fixed shortcut");
    let fallback = c[start..]
        .find("spx_status = spx_rt_mul(spx_ctx,")
        .expect("checked fallback")
        + start;
    let shortcut = &c[start..fallback];
    assert!(shortcut.contains("spx_ctx->trace == NULL"));
    assert!(shortcut.contains("spx_local_1 == INT64_C(12000000)"));
    assert!(shortcut.contains("spx_local_0 >= 0"));
    assert!(shortcut.contains("spx_local_0 < INT64_C(8796093022151)"));
    assert!(shortcut.contains("/* wide affine product */"));
    assert!(shortcut.contains("UINT64_C(3195552188529)"));
    assert!(shortcut.contains("UINT64_C(2983625309786)"));
    assert!(!shortcut.contains("__int128"));

    let zero = fixed.replace("acc * 31 + 17", "acc * 31 + 0");
    let c = emit(&zero);
    let start = c.find("/* checked affine countdown */").unwrap();
    let fallback = c[start..].find("spx_status = spx_rt_mul(spx_ctx,").unwrap() + start;
    let shortcut = &c[start..fallback];
    assert!(shortcut.contains("UINT64_C(3195552188529)"));
    assert!(shortcut.contains("UINT64_C(0)"));

    let narrow = fixed
        .replace("8796093022151", "256")
        .replace("count = 12000000", "count = 3");
    let c = emit(&narrow);
    let start = c.find("/* checked affine countdown */").unwrap();
    let fallback = c[start..].find("spx_status = spx_rt_mul(spx_ctx,").unwrap() + start;
    let shortcut = &c[start..fallback];
    assert!(shortcut.contains("UINT64_C(95) * (uint64_t)spx_local_0 + UINT64_C(241)"));
    assert!(!shortcut.contains("/* wide affine product */"));

    for rejected in [
        fixed.replace("acc * 31 + 17", "acc * 31 + 9223372036854775807"),
        fixed.replace("acc * 31 + 17", "acc * 31 + seed"),
        fixed.replace("acc * 31 + 17", "acc * 31 + -1"),
    ] {
        assert_ne!(rejected, fixed);
        let c = emit(&rejected);
        assert!(!c.contains("/* checked affine countdown */"), "{rejected}");
        assert!(c.contains("spx_status = spx_rt_mul(spx_ctx,"));
    }
}

#[test]
fn runtime_affine_countdown_keeps_checked_fallback() {
    use semaprax::{codegen, parse};
    use std::path::Path;

    let plain = include_str!("../../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx");
    let source = plain
        .replace("fn fold(seed: i64) -> i64 {", "fn fold(seed: i64, steps: i64) -> i64\n    requires seed >= 0 && seed < 4294967296 && steps >= 0\n    ensures result >= 0 && result < 4294967296\n{")
        .replace("count = 12000000", "count = steps")
        .replace("fold(1)", "fold(1, 12000000)")
        .replace("fold(17)", "fold(17, 12000000)");
    let path = Path::new("runtime-fold.spx");
    let emit = |text: &str| codegen::emit_c(&parse(text, path).unwrap()).unwrap();
    let marker = "/* runtime affine countdown */";
    for admitted in [
        source.clone(),
        source.replace("acc * 31 + count", "acc * 31 + 17"),
        source.replace("seed: i64, steps: i64", "steps: i64, seed: i64"),
    ] {
        let c = emit(&admitted);
        assert_eq!(c.matches(marker).count(), 1);
        let shortcut = c.find(marker).unwrap();
        let requires = c[..shortcut]
            .rfind("spx_rt_contract_with_arguments(spx_ctx, SPX_STATUS_CONTRACT_REQUIRES_FALSE,")
            .expect("requires");
        let fallback = shortcut
            + c[shortcut..]
                .find("spx_status = spx_rt_mul(spx_ctx,")
                .expect("checked fallback");
        let ensures = fallback
            + c[fallback..]
                .find("spx_rt_contract_with_arguments(spx_ctx, SPX_STATUS_CONTRACT_ENSURES_FALSE,")
                .expect("ensures");
        let result = ensures
            + c[ensures..]
                .find("*spx_result_out =")
                .expect("result publication");
        assert!(
            requires < shortcut && shortcut < fallback && fallback < ensures && ensures < result
        );
        assert!(c[shortcut..fallback].contains("spx_ctx->trace == NULL"));
    }

    for rejected in [
        source.replace("4294967296", "4294967297"),
        source.replace("acc * 31", "acc * 2147483649"),
        source.replace("count = count - 1", "count = count - 2"),
        source.replace("acc * 31 + count", "acc * 31 + seed"),
    ] {
        assert_ne!(rejected, source);
        let c = emit(&rejected);
        assert!(!c.contains(marker), "{rejected}");
        assert!(c.contains("spx_status = spx_rt_mul(spx_ctx,"));
    }
    let transcript = source
        .replace(
            "module folds;",
            "module folds;\npermit { process.stdout.write }",
        )
        .replace(
            "fn main() -> i64 {",
            "fn main() -> i64 uses { process.stdout.write } {\n    println(\"ok\");",
        );
    let program = parse(&transcript, path).unwrap();
    let c = codegen::emit_c_with_stdout_transcript(&program).unwrap();
    assert!(!c.contains(marker));
    assert!(c.contains("spx_status = spx_rt_mul(spx_ctx,"));
}
