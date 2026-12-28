use super::patch_fixture::Fixture;
use super::report_support::domain_digest;
use std::path::Path;

use super::sha256;
use semaprax::{graph, hir, parse, patch, patch_evidence, repair, review, target_evidence};

impl Fixture {
    fn v1(label: &str) -> Self {
        let source = "module evidence.target_v1;\n@id(\"target.helper\") fn helper()->i64{41}\n@id(\"app.main\") fn main()->i64{helper()+1}\n";
        let patch = format!(
            "base {}\nrename target.helper to answer\nrequire no-new-effects\n",
            graph::revision(&parse(source, Path::new("evidence-v2.spx")).unwrap())
        );
        Self::from_source(label, source, &patch)
    }

    fn new(label: &str) -> Self {
        let source = "module evidence.target_v2;\n@id(\"target.helper\") fn helper()->i64{41}\n@id(\"app.main\") fn main()->i64{helper()+1}\n";
        let patch = format!(
            "schema semaprax.semantic-patch.v2\nbase {}\nrename target.helper to answer\nrequire no-new-effects\n",
            graph::revision(&parse(source, Path::new("evidence-v2.spx")).unwrap())
        );
        Self::from_source(label, source, &patch)
    }

    fn v3(label: &str) -> Self {
        let source = "module evidence.target_rebase;\nfn helper(value:i64)->i64{value+1}\n@id(\"target.caller\") fn caller(value:i64)->i64{helper(value)}\n@id(\"app.main\") fn main()->i64{caller(41)}\n";
        let fixture = Self::from_source(label, source, "");
        let query =
            repair::DiagnosticRepairQuery::assign_function_id("auto:evidence.target_rebase.helper")
                .unwrap();
        let repairs: serde_json::Value =
            serde_json::from_str(&repair::query(&fixture.source, &query).unwrap()).unwrap();
        let preview: serde_json::Value = serde_json::from_str(
            &repair::instantiate(
                &fixture.source,
                repairs["repair"]["id"].as_str().unwrap(),
                &repair::PersistentDeclarationId::new("evidence.target_rebase.helper").unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        std::fs::write(&fixture.patch, preview["patch"]["source"].as_str().unwrap()).unwrap();
        fixture
    }

    fn generic_v2(label: &str) -> Self {
        let source = "module evidence.target_generic;\n@id(\"generic.marker\") fn marker<T,U>()->bool{true}\n@id(\"app.main\") fn main()->i64{if marker<i64,bool>() {42}else{0}}\n";
        let program = parse(source, Path::new("generic.spx")).unwrap();
        let resolved = hir::resolve(&program).unwrap();
        let main = resolved
            .functions
            .iter()
            .find(|function| function.id.as_str() == "app.main")
            .unwrap();
        let body = match &main.body.kind {
            hir::ResolvedExprKind::Block { tail, .. } => tail.as_ref(),
            _ => &main.body,
        };
        let hir::ResolvedExprKind::If { condition, .. } = &body.kind else {
            panic!("main body must be an if")
        };
        let hir::ResolvedExprKind::Call {
            instance: Some(instance),
            ..
        } = &condition.kind
        else {
            panic!("condition must be a materialized call")
        };
        let patch = format!(
            "schema semaprax.semantic-patch.v2\nbase {}\nreplace-call-type-argument expression {} template generic.marker old-instance {} index 0 from i64 to bool\nreplace-call-type-argument expression {} template generic.marker old-instance {} index 1 from bool to i64\nrequire no-new-effects\n",
            graph::revision(&program), condition.id, instance, condition.id, instance
        );
        Self::from_source(label, source, &patch)
    }
}

#[test]
fn generate_verify_and_apply_exact_v2() {
    let fixture = Fixture::new("roundtrip");
    let review_before = review::preview(&fixture.source, &fixture.patch).unwrap();
    let capsule = patch_evidence::generate_v2(&fixture.source, &fixture.patch).unwrap();
    assert_eq!(
        capsule,
        patch_evidence::generate_v2(&fixture.source, &fixture.patch).unwrap()
    );
    assert!(capsule.ends_with('\n'));
    let value: serde_json::Value = serde_json::from_str(&capsule).unwrap();
    assert_eq!(value["schema"], "semaprax.semantic-patch-evidence.v2");
    assert_eq!(value["target_evidence"]["id"], "evidence:1");
    assert_eq!(
        value["target_evidence"]["kind"],
        "semantic_target_evidence_v1"
    );
    assert_eq!(
        value["assessments"]["security_authority"],
        "unchanged_within_admitted_domain"
    );
    assert!(matches!(
        value["assessments"]["target_artifact"].as_str(),
        Some("change_proven" | "unchanged_within_admitted_domain")
    ));
    assert_eq!(value["budget"]["used_evidence_bytes"], capsule.len());
    assert_eq!(
        value["review"]["digest"],
        domain_digest(
            b"semaprax.semantic-patch-evidence.review-digest.v1\0",
            review_before.as_bytes(),
        )
    );
    let target_report = target_evidence::preview(&fixture.source, &fixture.patch).unwrap();
    assert_eq!(
        value["target_evidence"]["digest"],
        domain_digest(
            b"semaprax.semantic-target-evidence.report-digest.v1\0",
            target_report.as_bytes(),
        )
    );
    assert_eq!(
        value["budget"]["used_target_evidence_bytes"],
        target_report.len()
    );
    assert_eq!(
        review::preview(&fixture.source, &fixture.patch).unwrap(),
        review_before
    );
    std::fs::write(&fixture.evidence, &capsule).unwrap();
    let receipt =
        patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap();
    let receipt_value: serde_json::Value = serde_json::from_str(&receipt).unwrap();
    assert_eq!(
        receipt_value["schema"],
        "semaprax.semantic-patch-evidence-verification.v2"
    );
    assert_eq!(receipt_value["result"], "exact_replay");
    let revision =
        patch_evidence::apply_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap();
    assert_eq!(revision, value["candidate_revision"].as_str().unwrap());
    assert!(std::fs::read_to_string(&fixture.source)
        .unwrap()
        .contains("fn answer"));
    assert_eq!(sha256(&capsule).len(), 64);
    assert_eq!(sha256(&receipt).len(), 64);
}

#[test]
fn v1_and_receipt_confusion_fail_before_write() {
    let fixture = Fixture::new("confusion");
    let before = std::fs::read(&fixture.source).unwrap();
    let v1 = patch_evidence::generate(&fixture.source, &fixture.patch).unwrap();
    std::fs::write(&fixture.evidence, v1).unwrap();
    assert!(patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).is_err());
    assert!(patch_evidence::apply_v2(&fixture.source, &fixture.patch, &fixture.evidence).is_err());
    assert_eq!(std::fs::read(&fixture.source).unwrap(), before);
}

#[test]
fn mismatch_fails_before_stage_and_preserves_source() {
    let fixture = Fixture::new("mismatch");
    let before = std::fs::read(&fixture.source).unwrap();
    let mut capsule = patch_evidence::generate_v2(&fixture.source, &fixture.patch).unwrap();
    let position = capsule.find("sha256:").unwrap() + 7;
    capsule.replace_range(position..position + 1, "0");
    std::fs::write(&fixture.evidence, capsule).unwrap();
    assert!(patch_evidence::apply_v2(&fixture.source, &fixture.patch, &fixture.evidence).is_err());
    assert_eq!(std::fs::read(&fixture.source).unwrap(), before);
    assert!(std::fs::read_dir(&fixture.directory)
        .unwrap()
        .all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("semaprax-stage")));
}

#[test]
fn typed_target_overlay_distinguishes_projection_changes_from_identity_rebase() {
    let rename = Fixture::new("overlay-rename");
    let rename_capsule: serde_json::Value =
        serde_json::from_str(&patch_evidence::generate_v2(&rename.source, &rename.patch).unwrap())
            .unwrap();
    assert_eq!(
        rename_capsule["assessments"]["target_artifact"],
        "unchanged_within_admitted_domain"
    );

    let generic = Fixture::generic_v2("overlay-generic");
    let generic_capsule: serde_json::Value = serde_json::from_str(
        &patch_evidence::generate_v2(&generic.source, &generic.patch).unwrap(),
    )
    .unwrap();
    assert_eq!(
        generic_capsule["assessments"]["target_artifact"],
        "change_proven"
    );

    let rebase = Fixture::v3("overlay-rebase");
    let rebase_capsule: serde_json::Value =
        serde_json::from_str(&patch_evidence::generate_v2(&rebase.source, &rebase.patch).unwrap())
            .unwrap();
    assert_eq!(
        rebase_capsule["target_evidence"]["kind"],
        "semantic_target_evidence_v1"
    );
    assert_eq!(
        rebase_capsule["assessments"]["target_artifact"],
        "change_proven"
    );
    let rebase_target: serde_json::Value =
        serde_json::from_str(&target_evidence::preview(&rebase.source, &rebase.patch).unwrap())
            .unwrap();
    assert_eq!(rebase_target["targets"][0]["classification"], "changed");
    assert_ne!(
        rebase_target["targets"][0]["base_digest"],
        rebase_target["targets"][0]["candidate_digest"]
    );
}

#[test]
fn evidence_v2_apply_matches_patch_for_v1_v2_v3_and_second_apply_is_stale() {
    for (label, make_fixture) in [
        ("v1", Fixture::v1 as fn(&str) -> Fixture),
        ("v2", Fixture::new as fn(&str) -> Fixture),
        ("v3", Fixture::v3 as fn(&str) -> Fixture),
    ] {
        let evidence_fixture = make_fixture(&format!("parity-evidence-{label}"));
        let patch_fixture = Fixture::from_source(
            &format!("parity-patch-{label}"),
            &std::fs::read_to_string(&evidence_fixture.source).unwrap(),
            &std::fs::read_to_string(&evidence_fixture.patch).unwrap(),
        );
        let capsule =
            patch_evidence::generate_v2(&evidence_fixture.source, &evidence_fixture.patch).unwrap();
        std::fs::write(&evidence_fixture.evidence, capsule).unwrap();
        let evidence_revision = patch_evidence::apply_v2(
            &evidence_fixture.source,
            &evidence_fixture.patch,
            &evidence_fixture.evidence,
        )
        .unwrap();
        let patch_revision = patch::apply(&patch_fixture.source, &patch_fixture.patch).unwrap();
        assert_eq!(evidence_revision, patch_revision, "{label}");
        assert_eq!(
            std::fs::read(&evidence_fixture.source).unwrap(),
            std::fs::read(&patch_fixture.source).unwrap(),
            "{label}"
        );

        let already_applied = std::fs::read(&evidence_fixture.source).unwrap();
        let error = patch_evidence::apply_v2(
            &evidence_fixture.source,
            &evidence_fixture.patch,
            &evidence_fixture.evidence,
        )
        .unwrap_err();
        assert_eq!(error[0].code, "SPX-G409", "{label}");
        assert_eq!(
            std::fs::read(&evidence_fixture.source).unwrap(),
            already_applied
        );
    }
}

#[test]
fn v2_strict_parser_and_independent_replay_reject_hostile_capsules() {
    let fixture = Fixture::new("hostile");
    let capsule = patch_evidence::generate_v2(&fixture.source, &fixture.patch).unwrap();
    let value: serde_json::Value = serde_json::from_str(&capsule).unwrap();
    let first_digest = value["source"]["digest"].as_str().unwrap();
    let mutated_digest = format!(
        "{}{}",
        &first_digest[..first_digest.len() - 1],
        if first_digest.ends_with('0') {
            "1"
        } else {
            "0"
        }
    );
    let ordered_prefix = format!(
        "{{\"schema\":\"semaprax.semantic-patch-evidence.v2\",\"source_graph_schema\":{},",
        serde_json::to_string(value["source_graph_schema"].as_str().unwrap()).unwrap()
    );
    let reordered_prefix = format!(
        "{{\"source_graph_schema\":{},\"schema\":\"semaprax.semantic-patch-evidence.v2\",",
        serde_json::to_string(value["source_graph_schema"].as_str().unwrap()).unwrap()
    );
    let canonical_mismatches = [
        capsule.replacen(first_digest, &mutated_digest, 1),
        capsule.replacen(
            value["candidate_revision"].as_str().unwrap(),
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            1,
        ),
        capsule.replacen(
            value["target_evidence"]["digest"].as_str().unwrap(),
            "sha256:1111111111111111111111111111111111111111111111111111111111111111",
            1,
        ),
    ];
    for (index, hostile) in canonical_mismatches.into_iter().enumerate() {
        std::fs::write(&fixture.evidence, hostile).unwrap();
        let error = patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence)
            .unwrap_err();
        assert_eq!(error[0].code, "SPX-G132", "binding mutation {index}");
    }

    let malformed = [
        format!("\u{feff}{capsule}"),
        format!(" {capsule}"),
        capsule.replace('\n', "\r\n"),
        format!("{capsule}\n"),
        capsule.replacen(
            "{\"schema\":\"semaprax.semantic-patch-evidence.v2\",",
            "{",
            1,
        ),
        capsule.replacen("{\"schema\":", "{\"extra\":0,\"schema\":", 1),
        capsule.replacen(
            "{\"schema\":",
            "{\"schema\":\"semaprax.semantic-patch-evidence.v2\",\"schema\":",
            1,
        ),
        capsule.replacen(
            "no_project_test_discovery_or_execution",
            "project_tests_executed",
            1,
        ),
        capsule.replacen(
            "\"max_source_bytes\":16777216",
            "\"max_source_bytes\":16777215",
            1,
        ),
        capsule.replacen(
            "\"security_authority\":\"unchanged_within_admitted_domain\"",
            "\"security_authority\":\"approved\"",
            1,
        ),
        capsule.replacen(&ordered_prefix, &reordered_prefix, 1),
        format!("{}0{}\n", "[".repeat(9), "]".repeat(9)),
    ];
    for (index, hostile) in malformed.into_iter().enumerate() {
        std::fs::write(&fixture.evidence, hostile).unwrap();
        let error = patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence)
            .unwrap_err();
        assert_eq!(error[0].code, "SPX-G130", "format mutation {index}");
    }

    std::fs::write(&fixture.evidence, [0xff, 0xfe]).unwrap();
    assert_eq!(
        patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap_err()
            [0]
        .code,
        "SPX-G130"
    );

    std::fs::write(&fixture.evidence, &capsule).unwrap();
    let receipt =
        patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap();
    std::fs::write(&fixture.evidence, receipt).unwrap();
    assert_eq!(
        patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap_err()
            [0]
        .code,
        "SPX-G130"
    );

    let foreign_source = "module evidence.hostile_foreign;\n@id(\"foreign.helper\") fn helper()->i64{2}\n@id(\"app.main\") fn main()->i64{helper()}\n";
    let foreign_patch = format!(
        "schema semaprax.semantic-patch.v2\nbase {}\nrename foreign.helper to changed\nrequire no-new-effects\n",
        graph::revision(&parse(foreign_source, "foreign.spx").unwrap())
    );
    let foreign = Fixture::from_source("hostile-foreign", foreign_source, &foreign_patch);
    let rehashed_foreign = patch_evidence::generate_v2(&foreign.source, &foreign.patch).unwrap();
    std::fs::write(&fixture.evidence, rehashed_foreign).unwrap();
    assert_eq!(
        patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap_err()
            [0]
        .code,
        "SPX-G132"
    );
}

#[test]
fn v2_cli_arity_and_output_are_exact() {
    let fixture = Fixture::new("cli");
    let capsule = patch_evidence::generate_v2(&fixture.source, &fixture.patch).unwrap();
    let generated = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["patch-evidence-v2"])
        .arg(&fixture.source)
        .arg(&fixture.patch)
        .output()
        .unwrap();
    assert!(generated.status.success());
    assert_eq!(generated.stdout, capsule.as_bytes());
    std::fs::write(&fixture.evidence, &capsule).unwrap();

    let receipt =
        patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap();
    let verified = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["verify-patch-evidence-v2"])
        .arg(&fixture.source)
        .arg(&fixture.patch)
        .arg(&fixture.evidence)
        .output()
        .unwrap();
    assert!(verified.status.success());
    assert_eq!(verified.stdout, receipt.as_bytes());

    let capsule_value: serde_json::Value = serde_json::from_str(&capsule).unwrap();
    let applied = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["patch-with-evidence-v2"])
        .arg(&fixture.source)
        .arg(&fixture.patch)
        .arg(&fixture.evidence)
        .output()
        .unwrap();
    assert!(applied.status.success());
    assert_eq!(
        String::from_utf8(applied.stdout).unwrap(),
        format!(
            "applied semantic patch with exact evidence replay; graph is now {}\n",
            capsule_value["candidate_revision"].as_str().unwrap()
        )
    );

    let arity = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("patch-evidence-v2")
        .output()
        .unwrap();
    assert_eq!(arity.status.code(), Some(2));
}

/// Capsule and receipt known answers over the exact artifact bytes.
///
/// A capsule binds the Target Evidence report by digest, so these answers move
/// whenever that report moves — including when only its two backend target
/// rows move. Triage exactly as
/// `target_evidence::whole_report_sha_kats_cover_patch_v1_v2_v3` documents:
/// diff the reports field by field first, re-pin only when semantic identity
/// (`base_revision`, `candidate_revision`, `source.digest`, `patch.digest`,
/// `graphs.*`) is byte-identical, and fix the computation instead when it is
/// not.
///
/// Re-take history: `c69b09ed` (zeroed generated C temporaries) and
/// `ca1b21af` (emitted C 23638 -> 26671 bytes, Wasm core 193 -> 194 bytes;
/// identity unchanged — issues #80 and #81). Re-taken again for issue #293
/// P2-2, in step with `target_evidence`'s own re-take: only the embedded
/// Wasm core target row moved (194 -> 258 bytes for `kat-v1`/`kat-v2`, 210
/// -> 302 bytes for `kat-v3`), because the legacy scalar-core Wasm emitter
/// gained call-depth admission (`scalar_call_admission`); every identity
/// field was confirmed byte-identical first. Re-taken a third time in the
/// same P2-2 change, in step with `target_evidence`'s own third re-take: a
/// trapped call must not leave the live-frame counter poisoned for later
/// calls on the same instance, so the reset moved out of `main`'s own
/// (possibly recursive) body into a dedicated entry wrapper -- the embedded
/// Wasm core target row grew again, 258 -> 268 bytes for `kat-v1`/`kat-v2`,
/// 302 -> 313 bytes for `kat-v3`; every identity field was confirmed
/// byte-identical again first.
#[test]
fn capsule_and_receipt_sha_kats_cover_patch_v1_v2_v3() {
    // Since the v0.14.0 pins, native C grew by 3,736 bytes in every
    // base and candidate: 32 for cold/noinline in core.c and 3,704 for
    // public_failure.c explanations. All six reports agree outside native
    // digests, lengths and matching counters. Wasm and graph identity are
    // unchanged. Rebind the report, capsule and receipt for each validator.
    let fixtures = [
        Fixture::v1("kat-v1"),
        Fixture::new("kat-v2"),
        Fixture::v3("kat-v3"),
    ];
    let mut capsule_hashes = Vec::new();
    let mut receipt_hashes = Vec::new();
    let mut validator_263_capsule_hashes = Vec::new();
    let mut validator_263_receipt_hashes = Vec::new();
    let mut validator_261_capsule_hashes = Vec::new();
    let mut validator_261_receipt_hashes = Vec::new();
    let mut previous_capsule_hashes = Vec::new();
    let mut previous_receipt_hashes = Vec::new();
    for fixture in &fixtures {
        let capsule = patch_evidence::generate_v2(&fixture.source, &fixture.patch).unwrap();
        std::fs::write(&fixture.evidence, &capsule).unwrap();
        let receipt =
            patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence).unwrap();
        capsule_hashes.push(sha256(&capsule));
        receipt_hashes.push(sha256(&receipt));

        // Reconstruct the prior binding to prove that only validator metadata
        // changed; old capsules must still fail replay before source writes.
        let report = target_evidence::preview(&fixture.source, &fixture.patch).unwrap();
        let row = serde_json::json!({
            "report": report,
            "capsule": capsule,
            "receipt": receipt,
        })
        .to_string();
        assert!(
            row.len() <= 1024 * 1024,
            "patch evidence byte audit is bounded"
        );
        println!("SEMAPRAX_PATCH_EVIDENCE_BYTE_AUDIT={row}");
        let current_version = r#""validator_version":"0.264.0""#;
        assert_eq!(report.matches(current_version).count(), 1);
        let report_domain = b"semaprax.semantic-target-evidence.report-digest.v1\0";
        let artifact_domain = b"semaprax.semantic-patch-evidence.artifact-digest.v2\0";
        let report_digest = domain_digest(report_domain, report.as_bytes());
        let artifact_digest = domain_digest(artifact_domain, capsule.as_bytes());
        assert_eq!(capsule.matches(&report_digest).count(), 1);
        assert_eq!(receipt.matches(&report_digest).count(), 1);
        assert_eq!(receipt.matches(&artifact_digest).count(), 1);
        let bind_prior = |version: &str| {
            let previous_report = report.replace(
                current_version,
                &format!(r#""validator_version":"{version}""#),
            );
            let previous_report_digest = domain_digest(report_domain, previous_report.as_bytes());
            let previous_capsule = capsule.replace(&report_digest, &previous_report_digest);
            let previous_receipt = receipt
                .replace(&report_digest, &previous_report_digest)
                .replace(
                    &artifact_digest,
                    &domain_digest(artifact_domain, previous_capsule.as_bytes()),
                );
            (previous_capsule, previous_receipt)
        };
        let (validator_263_capsule, validator_263_receipt) = bind_prior("0.263.0");
        validator_263_capsule_hashes.push(sha256(&validator_263_capsule));
        validator_263_receipt_hashes.push(sha256(&validator_263_receipt));
        let (validator_261_capsule, validator_261_receipt) = bind_prior("0.261.0");
        validator_261_capsule_hashes.push(sha256(&validator_261_capsule));
        validator_261_receipt_hashes.push(sha256(&validator_261_receipt));
        let (previous_capsule, previous_receipt) = bind_prior("0.256.0");
        previous_capsule_hashes.push(sha256(&previous_capsule));
        previous_receipt_hashes.push(sha256(&previous_receipt));
        let before = std::fs::read(&fixture.source).unwrap();
        for stale in [&previous_capsule, &validator_263_capsule] {
            std::fs::write(&fixture.evidence, stale).unwrap();
            assert_eq!(
                patch_evidence::verify_v2(&fixture.source, &fixture.patch, &fixture.evidence)
                    .unwrap_err()[0]
                    .code,
                "SPX-G132"
            );
            assert_eq!(
                patch_evidence::apply_v2(&fixture.source, &fixture.patch, &fixture.evidence)
                    .unwrap_err()[0]
                    .code,
                "SPX-G132"
            );
            assert_eq!(std::fs::read(&fixture.source).unwrap(), before);
            assert!(std::fs::read_dir(&fixture.directory).unwrap().all(|entry| {
                !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("semaprax-stage")
            }));
        }
    }
    assert_eq!(
        previous_capsule_hashes,
        [
            "07ca84e816e5f35e604039cfd875efb05a96676dfd735957534456a745276707",
            "7f2b4b5e07f8cc7539c52492cd942e2e4c5b17c93ff4775cfbfe27a8b81000ef",
            "b8d72c0508c252ef3bf86d75b254983d2b3f1e309a409ef4aaa2edf621fbcc62",
        ]
    );
    assert_eq!(
        previous_receipt_hashes,
        [
            "1fecd15e6aac6519cc6fc35e826fa76883f1210a85a66ebc19e99334fd87ad13",
            "a23c8bf4326524abbb8bc8fc57664275f2f4df18ee355b0240db72a22f6f4fe5",
            "d14456faca6ba1205ec0620b8ac2203786f0c555b1ed91b08a93fe21f33a59b9",
        ]
    );
    assert_eq!(
        validator_261_capsule_hashes,
        [
            "7dd2bd77839c60bb1451ba17da40cae3a24214115244e3020270b39a6f4739a7",
            "c7c3cc86c15b9e81e4d741e99adcfc9fa7ff6e6a14ff16ea4abae6733c1bdcca",
            "ce7fbecb24817a06c92e4e523dc2ff24dfc3cf247d1638b632106acf55b5c142",
        ]
    );
    assert_eq!(
        validator_261_receipt_hashes,
        [
            "b6b5d6064b8f7a0fdb9a59e8eb87c617c9588d069264c245e89f154a3459f4af",
            "b8a0946bbf12dc272a8bb1e84eb63ab0c389e7dce647d13782042d7b05aff5ed",
            "baafc69b1ffa75239faab6e4583b7ddbe25c11440fd3e95189781087ef3d8449",
        ]
    );
    assert_eq!(
        validator_263_capsule_hashes,
        [
            "158033f154555dab90b146bddf38e54fa4d56e185b9dc81acfa9c5312f81f7e6",
            "2b78f2602550647f94b0060f164b3d88d36c47a0473dcb345ba7b8c67ce62486",
            "d2150911d5d9346edb1a7dc81a044e8dd9cf8807f8ae6d7171f6e23755027a02",
        ]
    );
    assert_eq!(
        validator_263_receipt_hashes,
        [
            "4c37447d1b8743a69da4ac604ba5393e69e8715e3d19af3866f767d7720d5596",
            "b939d284cf751ae5d7a791ed99a32c2acaff69034177c5b88b519ac295c04bd9",
            "93a91a2fe5ea74330a3c1cad83cc3f20fd85174240f284c8d5dedbb954ddeec9",
        ]
    );
    assert_eq!(
        capsule_hashes,
        [
            "01c9a4b19655bf406fdf8e931ee664e1dd9ab4841990792be08852125f8841ef",
            "aaa79b938a74eda3f33865e2baa64b771b011d1ec6692778db18773028182254",
            "fdd90b631eedd04cf33524f4b9c52938d095a0413ee7461a6f41cef644ce82a1",
        ]
    );
    assert_eq!(
        receipt_hashes,
        [
            "84922b65db62db4529fff994a34f92eb7c78766bcbaaec3ac764b3c420a8d5e3",
            "68a7bad817b5971729981521e125993b195901be499ed8176974334423d9d9dc",
            "efe48074f168263bf9972909c0c248789f98f8278d0ca3cb66d0149496c388ce",
        ]
    );
}
