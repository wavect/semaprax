#[path = "../support/cargo_consumer.rs"]
mod cargo_consumer;
#[path = "../support/surface_consumer.rs"]
mod surface_consumer;

use super::semantic_fixture;
use super::temp_dir::TempDir;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

use fs2::FileExt;
use semaprax::semantic_workspace_operations;

struct Fixture {
    root: TempDir,
    proposal: PathBuf,
    proposal_source: String,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let sources = [
            (
                "a/provider.spx",
                "module ops.provider; @id(\"ops.answer\") fn answer()->i64{1}",
            ),
            (
                "b/consumer.spx",
                "module ops.consumer; use function @id(\"ops.answer\") from ops.provider as answer; @id(\"ops.main\") fn main()->i64{answer()}",
            ),
        ];
        let (root, revision) = semantic_fixture::initialize(
            &format!("semantic-workspace-operations-v1-{label}"),
            &sources,
        );
        let proposal_source = format!(
            "{{\"schema\":\"semaprax.semantic-workspace-operations.v1\",\"base_workspace_revision\":\"{revision}\",\"entry_module\":\"ops.consumer\",\"operations\":[{{\"kind\":\"rename_declaration\",\"path\":\"a/provider.spx\",\"declaration_kind\":\"function\",\"target_id\":\"ops.answer\",\"from\":\"answer\",\"to\":\"response\"}},{{\"kind\":\"rename_import_alias\",\"path\":\"b/consumer.spx\",\"import_kind\":\"function\",\"target_id\":\"ops.answer\",\"target_module\":\"ops.provider\",\"from\":\"answer\",\"to\":\"response\"}}]}}\n"
        );
        let proposal = root.join("operations.json");
        std::fs::write(&proposal, &proposal_source).unwrap();
        Self {
            root,
            proposal,
            proposal_source,
        }
    }

    fn lock(&self) -> File {
        semantic_fixture::lock(&self.root)
    }

    fn inventory(&self) -> Vec<(String, bool, Vec<u8>)> {
        fn walk(root: &Path, path: &Path, facts: &mut Vec<(String, bool, Vec<u8>)>) {
            let mut entries = std::fs::read_dir(path)
                .unwrap()
                .map(|entry| entry.unwrap())
                .collect::<Vec<_>>();
            entries.sort_by_key(std::fs::DirEntry::file_name);
            for entry in entries {
                let path = entry.path();
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned();
                let metadata = std::fs::symlink_metadata(&path).unwrap();
                if metadata.is_dir() {
                    facts.push((relative, true, Vec::new()));
                    walk(root, &path, facts);
                } else {
                    facts.push((relative, false, std::fs::read(path).unwrap()));
                }
            }
        }
        let mut facts = Vec::new();
        walk(&self.root, &self.root, &mut facts);
        facts
    }

    fn assert_exclusive_reacquire(&self) {
        let lock = self.lock();
        FileExt::try_lock_exclusive(&lock).unwrap();
        FileExt::unlock(&lock).unwrap();
    }
}

fn run_cli(command: &str, fixture: &Fixture) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg(command)
        .arg(fixture.root.path())
        .arg(&fixture.proposal)
        .output()
        .unwrap()
}

fn raw_sha256(bytes: &[u8]) -> String {
    super::pin_capture::observe("operations", bytes, super::pin_capture::sha(bytes))
}

#[test]
fn public_api_cli_getters_kats_and_no_write_are_exact() {
    let fixture = Fixture::new("api");
    let before = fixture.inventory();
    let bundle = semantic_workspace_operations::derive(&fixture.root, &fixture.proposal).unwrap();
    super::pin_capture::record("operations-derivation", bundle.derivation().as_bytes());
    super::pin_capture::record(
        "operations-change",
        bundle.derived_change_proposal().as_bytes(),
    );
    let document: serde_json::Value = serde_json::from_str(bundle.derivation().trim_end()).unwrap();
    assert_eq!(
        document["operations_proposal"]["bytes"],
        fixture.proposal_source.len()
    );
    assert_eq!(fixture.inventory(), before);
    assert_eq!(
        bundle.operations_proposal_digest(),
        "sha256:3c7bf340a5313907edcec41748063e8666793ee76b903bc4e691871a843544b5"
    );
    assert_eq!(
        bundle.derived_change_proposal_digest(),
        "sha256:5c7a67d42ef76b3a241c0dc98f3d8919a799d3745bb6ae54a1d0289a51ee3e86"
    );
    assert_eq!(
        bundle.derivation_digest(),
        // Parsed derivation fields and fixed-point replay independently bind
        // this re-pinned whole-document digest.
        super::pin_capture::native_wire_pin_with_x86_capture(
            "sha256:0db2a5420fe0e0ebaa4db06a16142504df48bcf0c9990f7fda9d8b55ef433dd7",
            "sha256:59286957ec58ec69c8cbb641bff56dbfc8a1a744d149a72f098ede9aabd79750",
            "sha256:d5a8f87cc4e35853e1857dcca4cdbeceb4b7cc2e32b277198971b39a85bc20ee",
            concat!(
                "semaprax.semantic-workspace-operations-derivation.artifact-digest.v1\0",
                include_str!(
                    "../../docs/evidence/reporting-wire-x86-20261228/operations/derivation.json"
                )
            )
            .as_bytes(),
        )
    );
    assert!(bundle.derivation().ends_with('\n'));
    assert!(bundle.derived_change_proposal().ends_with('\n'));
    assert_eq!(
        semantic_workspace_operations::derivation(&fixture.root, &fixture.proposal).unwrap(),
        bundle.derivation()
    );
    assert_eq!(
        semantic_workspace_operations::derived_change_proposal(&fixture.root, &fixture.proposal)
            .unwrap(),
        bundle.derived_change_proposal()
    );
    assert_eq!(fixture.inventory(), before);
    fixture.assert_exclusive_reacquire();

    let cli_fixture = Fixture::new("cli");
    let derivation = run_cli("semantic-workspace-operations-derive", &cli_fixture);
    assert!(derivation.status.success());
    assert_eq!(derivation.stdout, bundle.derivation().as_bytes());
    assert!(derivation.stderr.is_empty());
    let change = run_cli(
        "semantic-workspace-operations-change-proposal",
        &cli_fixture,
    );
    assert!(change.status.success());
    assert_eq!(change.stdout, bundle.derived_change_proposal().as_bytes());
    assert!(change.stderr.is_empty());
}

#[test]
fn public_arity_locking_i216_and_mode_separation_are_fail_closed() {
    semantic_fixture::assert_arity(
        "semantic-workspace-operations-derive",
        "<root> <proposal.json>",
        &["one", "two", "three"],
    );
    semantic_fixture::assert_arity(
        "semantic-workspace-operations-change-proposal",
        "<root> <proposal.json>",
        &["one", "two", "three"],
    );

    let fixture = Fixture::new("locking");
    let before = fixture.inventory();
    let shared = fixture.lock();
    FileExt::try_lock_shared(&shared).unwrap();
    assert!(semantic_workspace_operations::derive(&fixture.root, &fixture.proposal).is_ok());
    FileExt::unlock(&shared).unwrap();
    let exclusive = fixture.lock();
    FileExt::try_lock_exclusive(&exclusive).unwrap();
    let diagnostics = semantic_workspace_operations::derive(&fixture.root, &fixture.proposal)
        .err()
        .unwrap();
    assert_eq!(diagnostics[0].code, "SPX-I210");
    FileExt::unlock(&exclusive).unwrap();
    assert_eq!(fixture.inventory(), before);
    fixture.assert_exclusive_reacquire();

    let missing = fixture.root.join("missing.json");
    let diagnostics = semantic_workspace_operations::derive(&fixture.root, &missing)
        .err()
        .unwrap();
    assert_eq!(diagnostics[0].code, "SPX-I216");
    assert_eq!(
        diagnostics[0].message,
        "could not read Semantic Workspace Operations proposal: open failed"
    );
    fixture.assert_exclusive_reacquire();

    for command in [
        "semantic-workspace-operations-derive",
        "semantic-workspace-operations-change-proposal",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg(command)
            .arg(fixture.root.path())
            .arg(&missing)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "error[SPX-I216]: could not read Semantic Workspace Operations proposal: open failed\n"
        );
    }

    let ordinary_root = semantic_fixture::ordinary_workspace();
    let diagnostics = semantic_workspace_operations::derive(&ordinary_root, &fixture.proposal)
        .err()
        .unwrap();
    assert_eq!(diagnostics[0].code, "SPX-G174");
}

#[test]
fn public_operations_evidence_verify_apply_api_cli_are_exact() {
    let fixture = Fixture::new("public-evidence");
    let before = fixture.inventory();
    let bundle =
        semantic_workspace_operations::generate_evidence(&fixture.root, &fixture.proposal).unwrap();
    super::pin_capture::record("operations-derivation", bundle.derivation().as_bytes());
    super::pin_capture::record(
        "operations-child-evidence",
        bundle.workspace_change_evidence().as_bytes(),
    );
    super::pin_capture::record(
        "operations-evidence",
        bundle.operations_evidence().as_bytes(),
    );
    assert_eq!(
        bundle.operations_proposal_digest(),
        "sha256:3c7bf340a5313907edcec41748063e8666793ee76b903bc4e691871a843544b5"
    );
    assert_eq!(
        bundle.derivation_digest(),
        // Parsed derivation fields and fixed-point replay independently bind
        // this re-pinned whole-document digest.
        super::pin_capture::native_wire_pin_with_x86_capture(
            "sha256:0db2a5420fe0e0ebaa4db06a16142504df48bcf0c9990f7fda9d8b55ef433dd7",
            "sha256:59286957ec58ec69c8cbb641bff56dbfc8a1a744d149a72f098ede9aabd79750",
            "sha256:d5a8f87cc4e35853e1857dcca4cdbeceb4b7cc2e32b277198971b39a85bc20ee",
            concat!(
                "semaprax.semantic-workspace-operations-derivation.artifact-digest.v1\0",
                include_str!(
                    "../../docs/evidence/reporting-wire-x86-20261228/operations/derivation.json"
                )
            )
            .as_bytes(),
        )
    );
    assert_eq!(
        bundle.derived_change_proposal_digest(),
        "sha256:5c7a67d42ef76b3a241c0dc98f3d8919a799d3745bb6ae54a1d0289a51ee3e86"
    );
    assert_eq!(
        raw_sha256(bundle.workspace_change_evidence().as_bytes()),
        // Evidence reference and replay assertions independently bind this
        // re-pinned whole-document digest.
        super::pin_capture::native_wire_pin_with_x86_capture(
            "sha256:b6ef2b450daa6c9a09e730e28a3079976f00fa9b37b2a6abe26e17fa91f81138",
            "sha256:14c2cfca49446f591a3fa98fedd33a4e5ed10eb8f71a99645a06a59822bd566a",
            "sha256:2183a5f491f0bf441410d8a70f7db5d19bcd5d0fc129d15edd0ed5d796bd2a0c",
            include_bytes!(
                "../../docs/evidence/reporting-wire-x86-20261228/operations/child-evidence.json"
            ),
        )
    );
    assert_eq!(
        raw_sha256(bundle.operations_evidence().as_bytes()),
        // Evidence reference and replay assertions independently bind this
        // re-pinned whole-document digest.
        super::pin_capture::native_wire_pin_with_x86_capture(
            "sha256:d675be31765bba093f04c3b0a89216a4ad9e1472bfffa63574b003d2e94f78bb",
            "sha256:6dac41c8d1941ddbf9f696ce2b2399fcd73825e2625dc86f01e0e650e1225627",
            "sha256:14d718121234c740c0320b140c242d1d67b57617a897fe75e86fa1600e43c44f",
            include_bytes!(
                "../../docs/evidence/reporting-wire-x86-20261228/operations/evidence.json"
            ),
        )
    );
    assert!(bundle
        .workspace_change_evidence_digest()
        .starts_with("sha256:"));
    assert!(bundle.operations_evidence_digest().starts_with("sha256:"));
    assert!(bundle.derivation().ends_with('\n'));
    assert!(bundle.derived_change_proposal().ends_with('\n'));
    assert_eq!(fixture.inventory(), before);
    assert_eq!(
        semantic_workspace_operations::evidence(&fixture.root, &fixture.proposal).unwrap(),
        bundle.operations_evidence()
    );
    let cli_fixture = Fixture::new("public-evidence-cli");
    let cli = run_cli("semantic-workspace-operations-evidence", &cli_fixture);
    assert!(cli.status.success());
    assert_eq!(cli.stdout, bundle.operations_evidence().as_bytes());
    assert!(cli.stderr.is_empty());

    let evidence_path = fixture.root.join("operations-evidence.json");
    std::fs::write(&evidence_path, bundle.operations_evidence()).unwrap();
    let verification =
        semantic_workspace_operations::verify(&fixture.root, &fixture.proposal, &evidence_path)
            .unwrap();
    assert_eq!(
        raw_sha256(verification.as_bytes()),
        // Parsed receipt fields independently bind this re-pinned digest.
        super::pin_capture::native_wire_pin_with_x86_capture(
            "sha256:6d2fa7c230113135205b36e9fa1bf873e0020ff061b22795d21dad70060d65c7",
            "sha256:3e347c91faab5aeb910559f1e53eee78dd5e75b835f95606333ef43ae814aa10",
            "sha256:2888a50f2d6f90eb013d67197875762fafb3e3e0389e4efd4bed18ae5260314a",
            include_bytes!(
                "../../docs/evidence/reporting-wire-x86-20261228/operations/verification.json"
            ),
        )
    );
    let cli_verify = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("verify-semantic-workspace-operations-evidence")
        .arg(fixture.root.path())
        .arg(&fixture.proposal)
        .arg(&evidence_path)
        .output()
        .unwrap();
    assert!(cli_verify.status.success());
    assert_eq!(cli_verify.stdout, verification.as_bytes());
    assert!(cli_verify.stderr.is_empty());

    let apply_fixture = Fixture::new("public-apply");
    let apply_bundle = semantic_workspace_operations::generate_evidence(
        &apply_fixture.root,
        &apply_fixture.proposal,
    )
    .unwrap();
    let apply_evidence = apply_fixture.root.join("operations-evidence.json");
    std::fs::write(&apply_evidence, apply_bundle.operations_evidence()).unwrap();
    let application = semantic_workspace_operations::apply(
        &apply_fixture.root,
        &apply_fixture.proposal,
        &apply_evidence,
    )
    .unwrap();
    assert_eq!(
        raw_sha256(application.as_bytes()),
        // Parsed receipt fields independently bind this re-pinned digest.
        super::pin_capture::native_wire_pin_with_x86_capture(
            "sha256:2b21276016d0af2f15503b82d42a8ec9e462590597fed808d2273f7131ccc049",
            "sha256:c57a3a8b3d443d8e91e3a28595368e32ebbbc08d7a107b7a188764639ffa24ef",
            "sha256:c96eab87928d7dc12a31a48c3c7ca083b83fa8a38aa69997557162943caa0cf6",
            include_bytes!(
                "../../docs/evidence/reporting-wire-x86-20261228/operations/application.json"
            ),
        )
    );
    apply_fixture.assert_exclusive_reacquire();

    let cli_apply_fixture = Fixture::new("public-apply-cli");
    let cli_apply_bundle = semantic_workspace_operations::generate_evidence(
        &cli_apply_fixture.root,
        &cli_apply_fixture.proposal,
    )
    .unwrap();
    let cli_apply_evidence = cli_apply_fixture.root.join("operations-evidence.json");
    std::fs::write(&cli_apply_evidence, cli_apply_bundle.operations_evidence()).unwrap();
    let cli_apply = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("apply-semantic-workspace-operations-evidence")
        .arg(cli_apply_fixture.root.path())
        .arg(&cli_apply_fixture.proposal)
        .arg(&cli_apply_evidence)
        .output()
        .unwrap();
    assert!(cli_apply.status.success());
    assert_eq!(cli_apply.stdout, application.as_bytes());
    assert!(cli_apply.stderr.is_empty());
}

#[test]
fn public_operations_evidence_cli_arity_help_and_errors_are_exact() {
    semantic_fixture::assert_arity(
        "semantic-workspace-operations-evidence",
        "<root> <proposal.json>",
        &["root", "proposal", "extra"],
    );
    semantic_fixture::assert_arity(
        "verify-semantic-workspace-operations-evidence",
        "<root> <proposal.json> <evidence.json>",
        &["root", "proposal", "evidence", "extra"],
    );
    semantic_fixture::assert_arity(
        "apply-semantic-workspace-operations-evidence",
        "<root> <proposal.json> <evidence.json>",
        &["root", "proposal", "evidence", "extra"],
    );

    // The exhaustive command catalog lives under `help all`; the bare and
    // `--help` pages are the guided one-screen overview.
    let help = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["help", "all"])
        .output()
        .unwrap();
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    assert_eq!(
        help.lines()
            .filter(|line| line.contains("semantic-workspace-operations-"))
            .collect::<Vec<_>>(),
        [
            "semaprax semantic-workspace-operations-derive <root> <proposal.json>",
            "semaprax semantic-workspace-operations-change-proposal <root> <proposal.json>",
            "semaprax semantic-workspace-operations-evidence <root> <proposal.json>",
            "semaprax verify-semantic-workspace-operations-evidence <root> <proposal.json> <evidence.json>",
            "semaprax apply-semantic-workspace-operations-evidence <root> <proposal.json> <evidence.json>",
        ]
    );
}

#[test]
fn external_consumer_cannot_construct_format_clone_or_reach_private_operations_authority() {
    let root = TempDir::new("operations-external-surface");
    let source = r#"use semaprax::semantic_workspace_operations::{apply_with_hook, derive_with_hook, parse_proposal, OperationsDerivePoint, OperationsEvidencePoint, SemanticWorkspaceOperationsDerivation, SemanticWorkspaceOperationsEvidenceArtifacts};

fn require_clone<T: Clone>() {}
fn require_debug<T: std::fmt::Debug>() {}

fn main() {
    require_clone::<SemanticWorkspaceOperationsDerivation>();
    require_debug::<SemanticWorkspaceOperationsDerivation>();
    require_clone::<SemanticWorkspaceOperationsEvidenceArtifacts>();
    require_debug::<SemanticWorkspaceOperationsEvidenceArtifacts>();
    let _ = SemanticWorkspaceOperationsDerivation {
        operations_proposal_digest: String::new(),
        derived_change_proposal: String::new(),
        derived_change_proposal_digest: String::new(),
        derivation: String::new(),
        derivation_digest: String::new(),
    };
    let _ = derive_with_hook;
    let _ = apply_with_hook;
    let _ = parse_proposal;
    let _ = std::mem::size_of::<OperationsDerivePoint>();
    let _ = std::mem::size_of::<OperationsEvidencePoint>();
}
"#;
    let checked = surface_consumer::check(
        &root,
        "semaprax-operations-external-surface",
        [("src/main.rs", source)],
    )
    .output()
    .unwrap();
    assert!(!checked.status.success());
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert!(stderr.contains("derive_with_hook"));
    assert!(stderr.contains("parse_proposal"));
    assert!(stderr.contains("OperationsDerivePoint"));
    assert!(stderr.contains("OperationsEvidencePoint"));
    assert!(stderr.contains("apply_with_hook"));
    assert!(stderr.contains("Clone"));
    assert!(stderr.contains("Debug"));
    assert!(stderr.contains("private"));
}

#[path = "semantic_operations/reporting.rs"]
mod reporting;
