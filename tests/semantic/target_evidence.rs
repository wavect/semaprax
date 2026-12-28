use super::patch_fixture::Fixture;
use super::report_support::domain_digest;
use std::path::Path;
use std::process::Command;

use super::sha256;
use semaprax::{codegen, graph, parse, patch, repair, target_evidence, wasm};

impl Fixture {
    fn rename_v1(label: &str) -> Self {
        let source = "module target.rename_v1;\n@id(\"target.helper\") fn helper()->i64{41}\n@id(\"app.main\") fn main()->i64{helper()+1}\n";
        let patch = format!(
            "base {}\nrename target.helper to answer\nrequire no-new-effects\n",
            graph::revision(&parse(source, "target.spx").unwrap())
        );
        Self::from_source(label, source, &patch)
    }

    fn rename(label: &str) -> Self {
        let source = "module target.rename;\n@id(\"target.helper\") fn helper()->i64{41}\n@id(\"app.main\") fn main()->i64{helper()+1}\n";
        let patch = format!(
            "schema semaprax.semantic-patch.v2\nbase {}\nrename target.helper to answer\nrequire no-new-effects\n",
            graph::revision(&parse(source, "target.spx").unwrap())
        );
        Self::from_source(label, source, &patch)
    }

    fn rebase_v3(label: &str) -> Self {
        let source = "module target.rebase;\nfn helper(value:i64)->i64{value+1}\n@id(\"target.caller\") fn caller(value:i64)->i64{helper(value)}\n@id(\"app.main\") fn main()->i64{caller(41)}\n";
        let fixture = Self::from_source(label, source, "");
        let query =
            repair::DiagnosticRepairQuery::assign_function_id("auto:target.rebase.helper").unwrap();
        let repairs: serde_json::Value =
            serde_json::from_str(&repair::query(&fixture.source, &query).unwrap()).unwrap();
        let preview: serde_json::Value = serde_json::from_str(
            &repair::instantiate(
                &fixture.source,
                repairs["repair"]["id"].as_str().unwrap(),
                &repair::PersistentDeclarationId::new("target.rebase.helper").unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        std::fs::write(&fixture.patch, preview["patch"]["source"].as_str().unwrap()).unwrap();
        fixture
    }
}

#[test]
fn report_is_exact_typed_and_read_only() {
    let fixture = Fixture::rename("report");
    let before = std::fs::read(&fixture.source).unwrap();
    let report = target_evidence::preview(&fixture.source, &fixture.patch).unwrap();
    assert_eq!(
        target_evidence::preview(&fixture.source, &fixture.patch).unwrap(),
        report
    );
    assert!(!report.ends_with('\n'));
    assert_eq!(std::fs::read(&fixture.source).unwrap(), before);
    let value: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(value["schema"], "semaprax.semantic-target-evidence.v1");
    assert_eq!(value["graphs"]["classification"], "changed");
    assert_eq!(value["capabilities"]["classification"], "unchanged");
    assert_eq!(value["capabilities"]["added"], serde_json::json!([]));
    assert_eq!(value["capabilities"]["removed"], serde_json::json!([]));
    assert_eq!(value["targets"][1]["validation"], "wasmparser_structural");
    assert_eq!(value["targets"][1]["validator_version"], "0.264.0");
    // Keep report metadata tied to the actual pinned dependency.
    assert!(include_str!("../../Cargo.toml").contains(&format!(
        "wasmparser = {{ version = \"={}\"",
        value["targets"][1]["validator_version"].as_str().unwrap()
    )));
    assert_eq!(value["targets"][1]["validator_features"], "all");
    assert!(value["nonclaims"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("no_project_test_discovery_or_execution")));
    assert!(value["nonclaims"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!(
            "not_target_verified_or_runtime_conformant"
        )));
    assert_eq!(value["budget"]["used_output_bytes"], report.len());
    assert_eq!(sha256(&report).len(), 64);
}

#[test]
fn cli_has_exact_arity_and_one_lf() {
    let fixture = Fixture::rename("cli");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["target-evidence"])
        .arg(&fixture.source)
        .arg(&fixture.patch)
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.ends_with('\n'));
    assert!(!stdout[..stdout.len() - 1].contains('\n'));

    let rejected = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("target-evidence")
        .output()
        .unwrap();
    assert_eq!(rejected.status.code(), Some(2));
}

#[test]
fn stale_patch_preserves_source() {
    let source = "module target.stale;\n@id(\"app.main\") fn main()->i64{1}\n";
    let fixture = Fixture::from_source(
        "stale",
        source,
        "base sha256:0000000000000000000000000000000000000000000000000000000000000000\nrename app.main to entry\n",
    );
    let before = std::fs::read(&fixture.source).unwrap();
    assert!(target_evidence::preview(&fixture.source, &fixture.patch).is_err());
    assert_eq!(std::fs::read(&fixture.source).unwrap(), before);
}

#[test]
fn patch_bound_and_many_front_edits_fail_closed_or_build_once() {
    let source = "module target.patch_bound;\n@id(\"app.main\") fn main()->i64{1}\n";
    let fixture = Fixture::from_source("patch-bound", source, &"x".repeat(4 * 1024 * 1024 + 1));
    let error = target_evidence::preview(&fixture.source, &fixture.patch).unwrap_err();
    assert_eq!(error[0].code, "SPX-G140");

    let mut source = String::from(
        "module target.many_edits;\n@id(\"target.helper\") fn helper()->i64{1}\n@id(\"app.main\") fn main()->i64{\n",
    );
    for index in 0..64 {
        source.push_str(&format!("let value{index}=helper();\n"));
    }
    source.push_str("value63}\n");
    let patch = format!(
        "schema semaprax.semantic-patch.v2\nbase {}\nrename target.helper to renamed\nrequire no-new-effects\n",
        graph::revision(&parse(&source, "many-edits.spx").unwrap())
    );
    let fixture = Fixture::from_source("many-edits", &source, &patch);
    let report = target_evidence::preview(&fixture.source, &fixture.patch).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&report).unwrap()["budget"]["used_call_sites"],
        64
    );
}

#[test]
fn source_and_operation_limits_accept_exact_and_reject_one_more() {
    let prefix = "module target.source_bound;\n@id(\"target.helper\") fn helper()->i64{1}\n@id(\"app.main\") fn main()->i64{helper()}\n";
    let mut exact_source = prefix.to_owned();
    exact_source.extend(std::iter::repeat_n(
        ' ',
        16 * 1024 * 1024 - exact_source.len(),
    ));
    let exact_patch = format!(
        "base {}\nrename target.helper to renamed\n",
        graph::revision(&parse(&exact_source, "source-bound.spx").unwrap())
    );
    let fixture = Fixture::from_source("source-exact", &exact_source, &exact_patch);
    let report: serde_json::Value =
        serde_json::from_str(&target_evidence::preview(&fixture.source, &fixture.patch).unwrap())
            .unwrap();
    assert_eq!(report["budget"]["used_source_bytes"], 16 * 1024 * 1024);

    exact_source.push(' ');
    let fixture = Fixture::from_source("source-over", &exact_source, &exact_patch);
    assert_eq!(
        target_evidence::preview(&fixture.source, &fixture.patch).unwrap_err()[0].code,
        "SPX-G140"
    );

    let source = "module target.operation_bound;\n@id(\"target.helper\") fn helper()->i64{1}\n@id(\"app.main\") fn main()->i64{helper()}\n";
    let revision = graph::revision(&parse(source, "operation-bound.spx").unwrap());
    let patch = format!(
        "base {revision}\n{}",
        "rename target.helper to renamed\n".repeat(4096)
    );
    let fixture = Fixture::from_source("operations-exact", source, &patch);
    let report: serde_json::Value =
        serde_json::from_str(&target_evidence::preview(&fixture.source, &fixture.patch).unwrap())
            .unwrap();
    assert_eq!(report["budget"]["used_operations"], 4096);

    let patch = format!(
        "base {revision}\n{}",
        "rename target.helper to renamed\n".repeat(4097)
    );
    let fixture = Fixture::from_source("operations-over", source, &patch);
    assert_eq!(
        target_evidence::preview(&fixture.source, &fixture.patch).unwrap_err()[0].code,
        "SPX-G140"
    );
}

#[test]
fn exact_candidate_artifacts_are_digest_bound_before_hosted_execution() {
    let fixture = Fixture::rename("hosted-artifacts");
    let report: serde_json::Value =
        serde_json::from_str(&target_evidence::preview(&fixture.source, &fixture.patch).unwrap())
            .unwrap();
    patch::apply(&fixture.source, &fixture.patch).unwrap();
    let candidate_source = std::fs::read_to_string(&fixture.source).unwrap();
    let candidate = parse(&candidate_source, &fixture.source).unwrap();

    let c = codegen::emit_c(&candidate).unwrap();
    assert_eq!(
        domain_digest(
            b"semaprax.semantic-target-evidence.native-c11-source-digest.v1\0",
            c.as_bytes(),
        ),
        report["targets"][0]["candidate_digest"]
    );
    for optimization in ["-O0", "-O2"] {
        let c_path = fixture
            .directory
            .join(format!("candidate-{optimization}.c"));
        let executable = fixture.directory.join(format!(
            "candidate-{optimization}{}",
            std::env::consts::EXE_SUFFIX
        ));
        std::fs::write(&c_path, &c).unwrap();
        let compiled = Command::new("clang")
            .args(["-std=c11", optimization, "-Wall", "-Wextra", "-Werror"])
            .arg(&c_path)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "candidate C failed at {optimization}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let executed = Command::new(&executable).output().unwrap();
        assert!(executed.status.success());
        assert_eq!(String::from_utf8_lossy(&executed.stdout).trim(), "42");
    }

    let wasm_bytes = wasm::emit_module(&candidate).unwrap();
    assert_eq!(
        domain_digest(
            b"semaprax.semantic-target-evidence.wasm-core-module-digest.v1\0",
            &wasm_bytes,
        ),
        report["targets"][1]["candidate_digest"]
    );
    let web = fixture.directory.join("candidate-web");
    wasm::build_web(&candidate, &web).unwrap();
    assert_eq!(std::fs::read(web.join("app.wasm")).unwrap(), wasm_bytes);
    let executed = Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs"))
        .arg(&web)
        .output()
        .expect("hosted Target Evidence gate requires Node");
    assert!(
        executed.status.success(),
        "candidate Wasm failed: {}",
        String::from_utf8_lossy(&executed.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&executed.stdout).trim(), "42");
}

#[test]
fn string_cleanup_evidence_binds_current_production_c_and_rejects_foreign_binding() {
    // This is compiler-artifact replay evidence, not native or Wasm execution.
    // The String-bearing function must use current production cleanup, never
    // an older alternate emitter selected to retain a historical digest.
    let source = "module target.string_cleanup;\n@id(\"target.helper\") fn helper()->i64{41}\n@id(\"app.main\") fn main()->i64{let text=\"ordinary\\u{0}suffix\";string_len(text)+helper()}\n";
    let patch = format!(
        "schema semaprax.semantic-patch.v2\nbase {}\nrename target.helper to answer\nrequire no-new-effects\n",
        graph::revision(&parse(source, "string-cleanup.spx").unwrap())
    );
    let fixture = Fixture::from_source("string-cleanup-binding", source, &patch);
    let before = std::fs::read(&fixture.source).unwrap();
    let report = target_evidence::preview(&fixture.source, &fixture.patch).unwrap();
    let value: serde_json::Value = serde_json::from_str(&report).unwrap();
    let native = codegen::emit_c(&parse(source, &fixture.source).unwrap()).unwrap();
    // String is now lowered through the owned-Bytes plan (see
    // `85014337` and the subsequent String-variant work). The live-set
    // is tracked as `spx_bytes_*` rather than a dedicated
    // "live String overwritten" invariant, but the String representation
    // itself is still `spx_string_v10` with `spx_string_*` helpers.
    assert!(native.contains("struct spx_string_v10"));
    assert!(native.contains("spx_string_from_literal"));
    assert!(native.contains("spx_string_len"));
    assert!(native.contains("spx_string_drop"));
    assert!(native.contains("Bytes plan initialize liveness"));
    assert!(!native.contains("strlen(spx_source)"));
    assert_eq!(value["targets"][0]["base_bytes"], native.len());
    assert_eq!(
        value["targets"][0]["base_digest"],
        domain_digest(
            b"semaprax.semantic-target-evidence.native-c11-source-digest.v1\0",
            native.as_bytes(),
        )
    );

    let capsule = semaprax::patch_evidence::generate_v2(&fixture.source, &fixture.patch).unwrap();
    let capsule_value: serde_json::Value = serde_json::from_str(&capsule).unwrap();
    let target_digest = domain_digest(
        b"semaprax.semantic-target-evidence.report-digest.v1\0",
        report.as_bytes(),
    );
    assert_eq!(capsule_value["target_evidence"]["digest"], target_digest);
    assert_eq!(
        capsule_value["budget"]["used_base_native_c11_bytes"],
        native.len()
    );
    let evidence_path = fixture.directory.join("string-evidence.json");
    std::fs::write(&evidence_path, &capsule).unwrap();
    semaprax::patch_evidence::verify_v2(&fixture.source, &fixture.patch, &evidence_path).unwrap();

    // Preserve canonical shape and length, but bind a different target report.
    // This is a hostile binding, not a fabricated previous-compiler capsule.
    let mut foreign_digest = target_digest.clone();
    let changed = if foreign_digest.ends_with('0') {
        "1"
    } else {
        "0"
    };
    foreign_digest.replace_range(foreign_digest.len() - 1.., changed);
    std::fs::write(
        &evidence_path,
        capsule.replacen(&target_digest, &foreign_digest, 1),
    )
    .unwrap();
    let rejected =
        semaprax::patch_evidence::verify_v2(&fixture.source, &fixture.patch, &evidence_path)
            .unwrap_err();
    assert_eq!(rejected[0].code, "SPX-G132");
    assert_eq!(std::fs::read(&fixture.source).unwrap(), before);

    patch::apply(&fixture.source, &fixture.patch).unwrap();
    let candidate = parse(
        &std::fs::read_to_string(&fixture.source).unwrap(),
        &fixture.source,
    )
    .unwrap();
    let native = codegen::emit_c(&candidate).unwrap();
    assert!(native.contains("spx_string_drop"));
    assert_eq!(value["targets"][0]["candidate_bytes"], native.len());
    assert_eq!(
        value["targets"][0]["candidate_digest"],
        domain_digest(
            b"semaprax.semantic-target-evidence.native-c11-source-digest.v1\0",
            native.as_bytes(),
        )
    );
}

#[test]
fn absolute_paths_remain_regular_fixture_paths() {
    let fixture = Fixture::rename("paths");
    assert!(Path::new(&fixture.source).is_absolute());
}

#[test]
fn graph_v10_through_v14_target_projections_are_admitted() {
    let cases = [
        (
            "module target.schema_v10;\n@id(\"schema.target\") fn target()->i64{1}\n@id(\"app.main\") fn main()->i64{target()}\n",
            "schema.target",
            "semaprax.graph.v10",
        ),
        (
            "module target.schema_v11;\n@id(\"schema.target\") fn target(input:Option<i64>)->Option<bool>{let checked=input?;Option<bool>::Some { value: checked>0 }}\n@id(\"app.main\") fn main()->i64{0}\n",
            "schema.target",
            "semaprax.graph.v11",
        ),
        (
            include_str!("../../platform-tests/component-runtime/v7.spx"),
            "component.transform-i64-bool",
            "semaprax.graph.v12",
        ),
        (
            include_str!("../../platform-tests/component-runtime/v8.spx"),
            "component.pattern.preserve-phantom-i64",
            "semaprax.graph.v13",
        ),
        (
            "module target.schema_v14;\n@id(\"schema.target\") fn target<T>()->bool{true}\n@id(\"app.main\") fn main()->i64{if target<i64>(){1}else{0}}\n",
            "schema.target",
            "semaprax.graph.v14",
        ),
    ];
    for (index, (source, target, schema)) in cases.into_iter().enumerate() {
        let patch = format!(
            "base {}\nrename {target} to renamed_{index}\n",
            graph::revision(&parse(source, "schema.spx").unwrap())
        );
        let fixture = Fixture::from_source(&format!("schema-{index}"), source, &patch);
        let report: serde_json::Value = serde_json::from_str(
            &target_evidence::preview(&fixture.source, &fixture.patch).unwrap(),
        )
        .unwrap();
        assert_eq!(report["source_graph_schema"], schema);
        assert_eq!(report["capabilities"]["classification"], "unchanged");
    }
}

/// Whole-report known answers over the exact API report bytes.
///
/// The report carries both semantic identity (`base_revision`,
/// `candidate_revision`, `source.digest`, `patch.digest`, `graphs.*.digest`,
/// `graphs.*.bytes`) and the two backend target rows (`targets[*]` digests and
/// bytes, plus the matching `budget.used_*_native_c11_bytes` and
/// `budget.used_*_wasm_core_bytes`). A single SHA over the whole document
/// cannot say which of those moved, so triage a failure before re-pinning:
///
/// * Only the target rows moved: the emitted native C11 translation unit or
///   the Wasm core module changed. Identity is intact, the report is correct,
///   and a re-take is the right response. Name the backend change that moved
///   it in the commit message.
/// * Any identity field moved: graph identity or graph accounting changed.
///   Do **not** re-pin. Fix the computation, exactly as `ca1b21af` did for the
///   workspace graph pre-bound when an empty agent carrier entered
///   `used_builder_bytes` (issue #80).
///
/// Diff the two reports field by field — `semaprax target-evidence <file>
/// <patch.spatch>` prints one — rather than comparing whole-document SHAs.
///
/// Re-take history, so the next reader does not have to reconstruct it:
///
/// * `c69b09ed` re-took these when zeroing the generated C temporaries moved
///   the emitted translation unit.
/// * `ca1b21af` re-took them again. Only the backend rows moved: the emitted
///   C grew 23638 -> 26671 bytes (`772a645d` native call-depth exhaustion
///   status, `17dc2c06` contract-failure argument detail), and the Wasm core
///   module grew 193 -> 194 bytes because `31931919` gave the
///   `env.spx_contract_fail` host import an `i32` status-code parameter.
///   Every identity field was byte-identical across that window, so the
///   re-take was correct; `ca1b21af` simply did not say so (issue #81).
/// * Re-taken again for issue #293 P2-2: only the Wasm core target row
///   moved. `fixture 0`/`fixture 1` (`rename_v1`/`rename`, one `helper`
///   call) grew 194 -> 258 bytes; `fixture 2` (`rebase_v3`, one `helper`
///   call through `caller`) grew 210 -> 302 bytes. The legacy scalar-core
///   Wasm emitter (`emit_resolved_module_internal`'s final branch, the
///   branch these plain scalar fixtures reach) gained call-depth admission:
///   one private live-frame counter global, plus one increment-and-check
///   prologue and one decrement epilogue per function
///   (`scalar_call_admission`), mirroring the aggregate builder's own
///   `call_admission` module (issue #293 P2-1). `budget.used_*_native_c11_bytes`
///   and every identity field (`base_revision`, `candidate_revision`,
///   `source.digest`, `patch.digest`, `graphs.*.digest`, `graphs.*.bytes`)
///   were confirmed byte-identical field by field before this re-take.
/// * Re-taken a third time in the same P2-2 change: only the Wasm core
///   target row moved again. `fixture 0`/`fixture 1` grew 258 -> 268 bytes;
///   `fixture 2` grew 302 -> 313 bytes. A coordinator review of the first
///   re-take found that a trapped call (refused call depth, checked-
///   arithmetic overflow, a false contract) left the live-frame counter
///   un-decremented forever after on that module instance, poisoning every
///   later call the host glue made on it (production host glue catches and
///   normalizes exactly this class of failure rather than discarding the
///   instance). The fix resets the counter at every genuine external entry
///   instead of inside a directly-exported function's own body (which may
///   be recursive): `main`, previously exported directly with no wrapper of
///   its own, now gets one purely to hold that reset, hence the extra
///   bytes; `scalar_exports`/`text_exports` wrappers (not reached by these
///   three fixtures) gained the identical reset in place. Identity fields
///   were confirmed byte-identical field by field again before this re-take.
/// * Re-taken for the v0.9.0 tag: the native C11 row grew 26671 -> 27032
///   bytes for `fixture 0` (Wasm core unchanged at 268 bytes), and the graph
///   revisions moved with the graph-surface additions since `77d68e492`
///   (`828ae6077` record invariants, `ba0789aa3` String Collections v1,
///   `8d4c2f8a3` REF-09..11). The same fingerprints re-derived the private
///   desktop provider's v3 export symbols in the same change.
#[test]
fn whole_report_sha_kats_cover_patch_v1_v2_v3() {
    let reports = [
        Fixture::rename_v1("kat-v1"),
        Fixture::rename("kat-v2"),
        Fixture::rebase_v3("kat-v3"),
    ]
    .map(|fixture| {
        let report = target_evidence::preview(&fixture.source, &fixture.patch).unwrap();
        assert!(
            report.len() <= 1024 * 1024,
            "target evidence byte audit is bounded"
        );
        println!("SEMAPRAX_TARGET_EVIDENCE_BYTE_AUDIT={report}");
        report
    });
    // Since the v0.14.0 pins, native C grew by 3,736 bytes in every
    // base and candidate: 32 for cold/noinline in core.c and 3,704 for
    // public_failure.c explanations. All six reports agree outside native
    // digests, lengths and matching counters. Wasm and graph identity are
    // unchanged. Rebind the report, capsule and receipt for each validator.
    // The validator upgrade changes only the version fact, not target bytes.
    assert_eq!(
        reports
            .each_ref()
            .map(|report| sha256(&report.replace("0.264.0", "0.256.0"))),
        [
            "b4c7ac3f50bff9bd36876e15f9e8f7d74d3f46b3421ee7b70e231fb6a9d1d2d3".to_owned(),
            "1f669ed7512a63568ba721e763eba286b42f07354de0fb5b103ce9e1d4eeb282".to_owned(),
            "c1200617e6b875d2878f199ae8250273e47b3beacd8db9b4a864359316d00e5d".to_owned(),
        ]
    );
    // The reviewed dependency bump changes exactly the validator-version fact.
    // Restore that fact alone to replay all three complete prior report KATs.
    assert_eq!(
        reports.each_ref().map(|report| sha256(&report.replace(
            "\"validator_version\":\"0.264.0\"",
            "\"validator_version\":\"0.261.0\"",
        ))),
        [
            "b8228caee7649b4ef31c91af88347bca0930607f2b64a7ec78f9f85e8f31bdbd".to_owned(),
            "15ddfda52ff404872df739971e7ffe24a374e38085343e8a91e68358bcec6661".to_owned(),
            "40ff1d8c1719b49ac8023738ea89b28ca052b8664e7000ffe622978a05c5995f".to_owned(),
        ]
    );
    assert_eq!(
        reports.each_ref().map(|report| sha256(&report.replace(
            "\"validator_version\":\"0.264.0\"",
            "\"validator_version\":\"0.263.0\"",
        ))),
        [
            "e01cb9d299219f10cd2e26e407ba4ec1f25313bd33eeed7a02dd680a2c6e9b65".to_owned(),
            "0851bce67e29c855138f486fa7c8e0e03e11e3ef50d534d3cb860aa557b3bdb0".to_owned(),
            "978f3038829baf701fb8f187c45fee3fab207f5cada4982c93dc17572cf5f716".to_owned(),
        ]
    );
    assert_eq!(
        reports.each_ref().map(|report| sha256(report)),
        [
            "eff0c91ccbf00e7d16a44d6b848fe92529d1bd355e0c494d85982f36cb7b9544".to_owned(),
            "cc3527ddbd538d027b2d1ec18f38a0c50b07432df66e254cbe49c500757a05e3".to_owned(),
            "73c03e75eaf4d3d4267e6d7ce1740dd0f24574fd387887b3f87bf006667aadb2".to_owned(),
        ]
    );
}
