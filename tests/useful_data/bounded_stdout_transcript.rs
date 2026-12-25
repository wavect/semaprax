use std::path::Path;

use semaprax::hosted_interpreter::execute_stdout_transcript;
use semaprax::interpreter::ResolvedEvaluationOutcome;
use semaprax::{codegen, graph, hir, parse, verify};

const SOURCE: &str = r#"
module test.stdout_transcript;

permit { process.stdout.write }

@id("app.main")
fn main() -> i64 uses { process.stdout.write } {
    let data = [65u8, 0u8, 66u8];
    let view = array_as_slice(data);
    let written = stdout_write(view);
    if written == 3usize { 7 } else { 0 }
}
"#;

/// Every value that decides the write and the result passes a generic call.
const GENERIC: &str = r#"
module test.stdout_generic;

permit { process.stdout.write }

@id("app.pick")
fn pick<T>(first: T, second: T, take: bool) -> T {
    if take { first } else { second }
}

@id("app.main")
fn main() -> i64 uses { process.stdout.write } {
    let data = [65u8, 0u8, 66u8];
    let view = array_as_slice(data);
    let written = pick<usize>(stdout_write(view), 0usize, true);
    if pick<bool>(written == 3usize, false, true) { pick<i64>(7, 8, true) } else { 0 }
}
"#;

fn resolved(source: &str) -> hir::ResolvedProgram {
    let ast = parse(source, Path::new("stdout-transcript.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    hir::resolve(&ast).unwrap()
}

#[test]
fn exact_effectful_write_seals_bytes_only_on_success_and_selects_graph_v18() {
    let program = resolved(SOURCE);
    let result = execute_stdout_transcript(&program, "app.main", 10_000).unwrap();
    assert_eq!(
        result.evaluation.outcome,
        ResolvedEvaluationOutcome::ReturnedI64(7)
    );
    assert_eq!(result.transcript, [65, 0, 66]);

    let ast = parse(SOURCE, Path::new("stdout-transcript-graph.spx")).unwrap();
    let json = graph::to_json(&ast).unwrap();
    assert!(json.contains("\"schema\":\"semaprax.graph.v18\""));
    assert!(json.contains("\"operation\":\"core.host.stdout-write\""));
    assert!(json.contains("\"publication\":\"terminal-success-only\""));
}

#[test]
fn missing_authority_and_uncalled_or_condition_writes_fail_closed() {
    let missing_uses = SOURCE.replace(
        "fn main() -> i64 uses { process.stdout.write }",
        "fn main() -> i64",
    );
    // The parser writes the output effect that a file leaves out (#3029).
    let ast = parse(&missing_uses, Path::new("missing-uses.spx")).unwrap();
    assert!(ast
        .functions
        .iter()
        .any(|function| function.effects == ["process.stdout.write"]));
    assert!(!verify::verify(&ast)
        .iter()
        .any(|item| item.code == "SPX-E102"));

    let two = SOURCE.replace(
        "let written = stdout_write(view);",
        "let first = stdout_write(view);\n    let written = stdout_write(view);",
    );
    // Repeated writes of a printing `main` become cumulative appends
    // (`docs/PRINTLN-V1.md`), which this single-write profile refuses.
    assert!(codegen::emit_hir_c_with_stdout_transcript(&resolved(&two)).is_err());
    let uncalled = two.replace(
        "@id(\"app.main\")\nfn main()",
        "@id(\"app.main\")\nfn main() -> i64 { 0 }\n\n@id(\"app.emit\")\nfn emit()",
    );
    let ast = parse(&uncalled, Path::new("two-writes.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.iter().any(|item| item.code == "SPX-T269"));

    let looped = SOURCE.replace(
        "let written = stdout_write(view);",
        "let mut written = 0usize;\n    while stdout_write(view) == 0usize { written = 3usize; false }",
    );
    let ast = parse(&looped, Path::new("looped-write.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.iter().any(|item| item.code == "SPX-T269"));
}

#[test]
fn generic_calls_write_like_their_concrete_counterpart() {
    let result = execute_stdout_transcript(&resolved(GENERIC), "app.main", 10_000).unwrap();
    assert_eq!(
        result.evaluation.outcome,
        ResolvedEvaluationOutcome::ReturnedI64(7)
    );
    assert_eq!(result.transcript, [65, 0, 66]);
    // A failure inside an instance discards the staged bytes.
    let failing = GENERIC.replace("{ first }", "{ if 1 / 0 == 0 { first } else { second } }");
    let result = execute_stdout_transcript(&resolved(&failing), "app.main", 10_000).unwrap();
    assert!(matches!(
        result.evaluation.outcome,
        ResolvedEvaluationOutcome::LanguageFailure(_)
    ));
    assert!(result.transcript.is_empty());
}

#[test]
fn a_forged_instance_is_refused_by_the_transcript_profile() {
    let program = resolved(GENERIC);
    let refused = |hostile: &hir::ResolvedProgram| {
        let hosted = execute_stdout_transcript(hostile, "app.main", 10_000).unwrap_err();
        assert_eq!(hosted.first().map(|item| item.code), Some("SPX-H006"));
        let native = codegen::emit_hir_c_with_stdout_transcript(hostile).unwrap_err();
        assert_eq!(native.code, "SPX-H006");
    };
    let mut absent = program.clone();
    absent.function_instances.remove(0);
    refused(&absent);
    let mut swapped = program.clone();
    let other = swapped.function_instances[1].function.clone();
    swapped.function_instances[0].function = other;
    refused(&swapped);
    let mut retyped = program;
    retyped.function_instances[0].type_arguments = vec![hir::ResolvedType::Char];
    refused(&retyped);
}

#[test]
fn staged_bytes_are_discarded_on_terminal_language_failure() {
    let source = SOURCE.replace(
        "if written == 3usize { 7 } else { 0 }",
        "if written == 3usize { 1 / 0 } else { 0 }",
    );
    let program = resolved(&source);
    let result = execute_stdout_transcript(&program, "app.main", 10_000).unwrap();
    assert!(matches!(
        result.evaluation.outcome,
        ResolvedEvaluationOutcome::LanguageFailure(_)
    ));
    assert!(result.transcript.is_empty());
}

fn assert_hosted_and_native_authority_rejection(program: &hir::ResolvedProgram) {
    let hosted = execute_stdout_transcript(program, "app.main", 10_000).unwrap_err();
    assert_eq!(hosted.first().map(|item| item.code), Some("SPX-T269"));
    let native = codegen::emit_hir_c_with_stdout_transcript(program).unwrap_err();
    assert_eq!(native.code, "SPX-T269");
    assert!(native.message.contains("authority mismatch"));
}

fn source_with_unused_inventory(declaration: &str) -> String {
    SOURCE.replace(
        "@id(\"app.main\")",
        &format!("{declaration}\n\n@id(\"app.main\")"),
    )
}

#[test]
fn standalone_hosted_and_native_profiles_reject_widened_authority_inventory() {
    let mut widened_permit = resolved(SOURCE);
    widened_permit.permits.push("process.network".to_owned());
    assert_hosted_and_native_authority_rejection(&widened_permit);

    let mut widened_effect = resolved(SOURCE);
    widened_effect.permits.push("process.network".to_owned());
    widened_effect.functions[0]
        .effects
        .push("process.network".to_owned());
    assert_hosted_and_native_authority_rejection(&widened_effect);

    let interface_source = SOURCE.replace(
        "@id(\"app.main\")",
        r#"@id("host.interface")
interface Host permits {} {
    @id("host.echo")
    import rust fn echo(value: i64) -> i64
        effects {}
        failure status "host.echo.v1";
}

@id("app.main")"#,
    );
    let ast = parse(&interface_source, Path::new("stdout-profile-interface.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let with_interface = hir::resolve(&ast).unwrap();
    assert_hosted_and_native_authority_rejection(&with_interface);

    let mut generic = resolved(GENERIC);
    generic.function_templates[0]
        .effects
        .push("process.stdout.write".to_owned());
    assert_hosted_and_native_authority_rejection(&generic);
    let mut generic = resolved(GENERIC);
    generic.function_instances[0]
        .function
        .effects
        .push("process.stdout.write".to_owned());
    assert_hosted_and_native_authority_rejection(&generic);

    let authored_type_inventories = [
        r#"@id("unused.record")
record UnusedRecord { @id("unused.record.value") value: i64, }"#,
        r#"@id("unused.resource")
resource UnusedResource { @id("unused.resource.drop") drop trivial; }"#,
        r#"@id("unused.variant")
variant UnusedVariant { @id("unused.variant.none") None, }"#,
        r#"@id("unused.class")
class UnusedClass { @id("unused.class.value") value: i64, }"#,
    ];
    for declaration in authored_type_inventories {
        let program = resolved(&source_with_unused_inventory(declaration));
        assert_hosted_and_native_authority_rejection(&program);
    }
}

#[test]
fn reserved_name_and_identity_cannot_be_shadowed_by_authored_declarations() {
    let function_name = r#"
module test.stdout_name_alias;
@id("evil.function")
fn stdout_write(value: borrow Slice<u8>) -> usize { 0usize }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let ast = parse(function_name, Path::new("stdout-name-alias.spx")).unwrap();
    assert!(verify::verify(&ast)
        .iter()
        .any(|item| item.code == "SPX-S113"));

    let declaration_aliases = [
        r#"module t; @id("core.host.stdout-write") record R { @id("r.x") x: i64, } @id("app.main") fn main() -> i64 { 0 }"#,
        r#"module t; @id("r") record R { @id("core.host.stdout-write") x: i64, } @id("app.main") fn main() -> i64 { 0 }"#,
        r#"module t; @id("v") variant V { @id("core.host.stdout-write") A, } @id("app.main") fn main() -> i64 { 0 }"#,
        r#"module t; @id("v") variant V { @id("v.a") A { @id("core.host.stdout-write") x: i64, }, } @id("app.main") fn main() -> i64 { 0 }"#,
        r#"module t; @id("core.host.stdout-write") interface Host permits {} {} @id("app.main") fn main() -> i64 { 0 }"#,
        r#"module t; @id("r") resource R { @id("core.host.stdout-write") drop trivial; } @id("app.main") fn main() -> i64 { 0 }"#,
        r#"module t; @id("c") class C { @id("c.x") x: i64, @id("core.host.stdout-write") fn value(self: C) -> i64 { self.x } } @id("app.main") fn main() -> i64 { 0 }"#,
    ];
    for (index, source) in declaration_aliases.into_iter().enumerate() {
        let ast = parse(
            source,
            Path::new(&format!("stdout-declaration-alias-{index}.spx")),
        )
        .unwrap();
        assert!(
            verify::verify(&ast)
                .iter()
                .any(|item| item.code == "SPX-S113"),
            "reserved declaration ID case {index} was admitted"
        );
    }

    let function_id = r#"
module test.stdout_id_alias;
@id("core.host.stdout-write")
fn impostor(value: borrow Slice<u8>) -> usize { 0usize }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let ast = parse(function_id, Path::new("stdout-id-alias.spx")).unwrap();
    assert!(verify::verify(&ast)
        .iter()
        .any(|item| item.code == "SPX-S113"));

    let import_alias = r#"
module test.stdout_import_alias;
interface Host permits {} {
    @id("core.host.stdout-write")
    import rust fn host_alias(value: i64) -> i64
        effects {}
        failure status "host.stdout.v1";
    @id("host.stdout-name")
    import rust fn stdout_write(value: i64) -> i64
        effects {}
        failure status "host.stdout-name.v1";
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let ast = parse(import_alias, Path::new("stdout-import-alias.spx")).unwrap();
    assert!(verify::verify(&ast)
        .iter()
        .any(|item| item.code == "SPX-S113"));
}

#[test]
fn hostile_hir_cannot_alias_compiler_owned_host_identity() {
    let mut function_alias = resolved(SOURCE);
    function_alias.functions[0].id = hir::DeclarationId::new("core.host.stdout-write");
    let diagnostic = hir::validate(&function_alias).unwrap_err();
    assert!(diagnostic
        .message
        .contains("aliases a compiler-owned host I/O operation"));

    let import_source = r#"
module test.stdout_hostile_import;
@id("host.interface")
interface Host permits {} {
    @id("host.echo")
    import rust fn echo(value: i64) -> i64
        effects {}
        failure status "host.echo.v1";
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let ast = parse(import_source, Path::new("stdout-hostile-import.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let mut import_alias = hir::resolve(&ast).unwrap();
    import_alias.interfaces[0].imports[0].id = hir::DeclarationId::new("core.host.stdout-write");
    let diagnostic = hir::validate(&import_alias).unwrap_err();
    assert!(diagnostic
        .message
        .contains("aliases a compiler-owned host I/O operation"));
}

#[test]
fn native_o0_o2_publish_exact_bytes_and_discard_after_failure() {
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let success = codegen::emit_hir_c_with_stdout_transcript(&resolved(SOURCE)).unwrap();
    let generic = codegen::emit_hir_c_with_stdout_transcript(&resolved(GENERIC)).unwrap();
    assert!(success.contains("spx_stdout_transcript_run_v1"));
    assert!(!success.contains("printf(\"%lld\\n\""));
    let failed_source = SOURCE.replace(
        "if written == 3usize { 7 } else { 0 }",
        "if written == 3usize { 1 / 0 } else { 0 }",
    );
    let failed = codegen::emit_hir_c_with_stdout_transcript(&resolved(&failed_source)).unwrap();
    let success_probe = r#"
int main(void) {
    struct spx_stdout_transcript_result_v1 observed;
    memset(&observed, 0xa5, sizeof(observed));
    if (!spx_stdout_transcript_run_v1(&observed)) return 10;
    if (observed.value != INT64_C(7) || observed.transcript_length != UINT64_C(3)) return 11;
    if (observed.transcript[0] != UINT8_C(65) || observed.transcript[1] != UINT8_C(0) || observed.transcript[2] != UINT8_C(66)) return 12;
    return 0;
}
"#;
    let failure_probe = r#"
int main(void) {
    struct spx_stdout_transcript_result_v1 observed;
    memset(&observed, 0xa5, sizeof(observed));
    if (spx_stdout_transcript_run_v1(&observed)) return 20;
    if (observed.transcript_length != UINT64_C(0)) return 21;
    for (size_t i = 0; i < sizeof(observed.transcript); ++i) if (observed.transcript[i] != UINT8_C(0)) return 22;
    return 0;
}
"#;
    for optimization in ["-O0", "-O2"] {
        for (kind, generated, probe) in [
            ("success", success.as_str(), success_probe),
            ("generic", generic.as_str(), success_probe),
            ("failure", failed.as_str(), failure_probe),
        ] {
            let binary = crate::backend::Binary::program(
                &format!("stdout-{kind}"),
                &format!("{generated}\n{probe}"),
                Some(optimization),
            );
            let executed = binary.command().output().unwrap();
            assert!(executed.status.success(), "native transcript probe failed");
        }
    }
}
