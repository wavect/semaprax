use semaprax::{format, parse, semantic_workspace, semantic_workspace_operations};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SERIAL: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    proposal: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "semaprax-semantic-workspace-operations-v1-{label}-{}-{serial}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        write_source(
            &root,
            "a/provider.spx",
            "module ops.provider; @id(\"ops.answer\") fn answer()->i64{1}",
        );
        write_source(
            &root,
            "b/consumer.spx",
            "module ops.consumer; use function @id(\"ops.answer\") from ops.provider as answer; @id(\"ops.main\") fn main()->i64{answer()}",
        );
        let path_set = root.join("paths.json");
        std::fs::write(
            &path_set,
            "{\"schema\":\"semaprax.workspace-semantic-path-set.v1\",\"files\":[{\"path\":\"a/provider.spx\"},{\"path\":\"b/consumer.spx\"}]}\n",
        )
        .unwrap();
        let revision = semantic_workspace::initialize(&root, &path_set).unwrap();
        let proposal_source = format!(
            "{{\"schema\":\"semaprax.semantic-workspace-operations.v1\",\"base_workspace_revision\":\"{revision}\",\"entry_module\":\"ops.consumer\",\"operations\":[{{\"kind\":\"rename_declaration\",\"path\":\"a/provider.spx\",\"declaration_kind\":\"function\",\"target_id\":\"ops.answer\",\"from\":\"answer\",\"to\":\"response\"}},{{\"kind\":\"rename_import_alias\",\"path\":\"b/consumer.spx\",\"import_kind\":\"function\",\"target_id\":\"ops.answer\",\"target_module\":\"ops.provider\",\"from\":\"answer\",\"to\":\"response\"}}]}}\n"
        );
        let proposal = root.join("operations.json");
        std::fs::write(&proposal, &proposal_source).unwrap();
        Self { root, proposal }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn write_source(root: &Path, path: &str, source: &str) {
    let destination = root.join(path);
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    let program = parse(source, path).unwrap();
    std::fs::write(destination, format::canonical(&program)).unwrap();
}

#[test]
fn capture_public_operations_receipts() {
    let fixture = Fixture::new("public-evidence");
    let bundle =
        semantic_workspace_operations::generate_evidence(&fixture.root, &fixture.proposal).unwrap();
    let evidence_path = fixture.root.join("operations-evidence.json");
    std::fs::write(&evidence_path, bundle.operations_evidence()).unwrap();
    let verification =
        semantic_workspace_operations::verify(&fixture.root, &fixture.proposal, &evidence_path)
            .unwrap();
    let apply_fixture = Fixture::new("public-apply");
    let bundle = semantic_workspace_operations::generate_evidence(
        &apply_fixture.root,
        &apply_fixture.proposal,
    )
    .unwrap();
    let evidence_path = apply_fixture.root.join("operations-evidence.json");
    std::fs::write(&evidence_path, bundle.operations_evidence()).unwrap();
    let application = semantic_workspace_operations::apply(
        &apply_fixture.root,
        &apply_fixture.proposal,
        &evidence_path,
    )
    .unwrap();
    let directory = Path::new("target/wire-diagnostic");
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(directory.join("operations-verification.json"), verification).unwrap();
    std::fs::write(directory.join("operations-application.json"), application).unwrap();
    std::fs::write(
        directory.join("operations-evidence.json"),
        bundle.operations_evidence(),
    )
    .unwrap();
}
