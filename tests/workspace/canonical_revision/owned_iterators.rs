//! Owned iterator semantics are retained by the same workspace and ProgramRoot.
use super::*;

const SOURCE: &str = r#"module fixture.app;
@id("fixture.consume") fn consume(value: own Bytes) -> usize {
    let view = bytes_as_slice(value); byte_len(view)
}
@id("fixture.main") fn main() -> i64 {
    let payload = [1u8];
    let values = vec_push<Bytes>(vec_with_capacity<Bytes>(1usize), bytes_copy(array_as_slice(payload)));
    let mut total = 0usize;
    for own item in vec_into_iter<Bytes>(values) { total = total + consume(item); 0 }
    if total == 1usize { 0 } else { 1 }
}
@id("fixture.public") fn published() -> i64 { 0 }
"#;

const RECORD_SOURCE: &str = r#"module fixture.app;
@id("fixture.item") record Item {
 @id("fixture.item.left") left:Bytes,
 @id("fixture.item.right") right:Bytes,
 @id("fixture.item.marker") marker:i64,
}
@id("fixture.consume") fn consume(value:own Item)->i64 {
 match own value {Item{left,right,marker}=>marker,}
}
@id("fixture.main") fn main()->i64 {
 let values=vec_push<Item>(vec_with_capacity<Item>(1usize),Item{left:bytes_zeroed(1usize),right:bytes_zeroed(2usize),marker:7});
 let mut total=0;
 for own item in vec_into_iter<Item>(values){total=total+consume(item);0}
 if total==7 {0}else{1}
}
@id("fixture.public") fn published()->i64 {0}
"#;

const IMPORTED_RECORD_SOURCE: &str = r#"module fixture.app;
use type @id("fixture.line") from fixture.types as Line;
@id("fixture.consume") fn consume(values:own Vec<Line>)->i64 {
 let mut total=0;
 for own line in vec_into_iter<Line>(values){
  match own line {Line{left,right,marker}=>{total=total+marker;0},}
 }
 total
}
@id("fixture.main") fn main()->i64 {
 let values=vec_push<Line>(vec_with_capacity<Line>(1usize),Line{left:bytes_zeroed(1usize),right:bytes_zeroed(2usize),marker:7});
 if consume(values)==7 {0}else{1}
}
@id("fixture.public") fn published()->i64 {0}
"#;

const IMPORTED_RECORD_PROVIDER: &str = r#"module fixture.types;
@id("fixture.line") record Line {
 @id("fixture.line.left") left:Bytes,
 @id("fixture.line.right") right:Bytes,
 @id("fixture.line.marker") marker:i64,
}
@id("fixture.types.marker") fn marker(value:i64)->i64 {value}
"#;

fn fixture(label: &str, source: &str) -> ProjectFixture {
    let fixture = owned_vec(label, false);
    if source.contains("fixture.consume") {
        let manifest = std::fs::read_to_string(fixture.manifest()).unwrap();
        let manifest = manifest.replace(
            "version = \"0.1.0\"",
            "version = \"0.1.0\"\nprofile = \"owned-data-api.v1\"",
        );
        let manifest = if source == RECORD_SOURCE || source == IMPORTED_RECORD_SOURCE {
            manifest.replace("web = [\"fixture.public\"]", "web = []")
        } else {
            manifest
        };
        std::fs::write(fixture.manifest(), manifest).unwrap();
    }
    let path = fixture.path().join("src/app.spx");
    let parsed = semaprax::parse(source, &path).unwrap();
    let canonical = semaprax::format::canonical(&parsed);
    assert_eq!(
        semaprax::format::canonical(&semaprax::parse(&canonical, &path).unwrap()),
        canonical
    );
    std::fs::write(path, canonical).unwrap();
    fixture
}

fn imported_record_fixture() -> ProjectFixture {
    let fixture = fixture("imported-record-iterator-root", IMPORTED_RECORD_SOURCE);
    let path = fixture.path().join("src/types.spx");
    let parsed = semaprax::parse(IMPORTED_RECORD_PROVIDER, &path).unwrap();
    std::fs::write(&path, semaprax::format::canonical(&parsed)).unwrap();
    let manifest = std::fs::read_to_string(fixture.manifest()).unwrap();
    std::fs::write(
        fixture.manifest(),
        manifest.replace(
            "sources = [\"src/app.spx\", \"src/tests.spx\"]",
            "sources = [\"src/app.spx\", \"src/tests.spx\", \"src/types.spx\"]",
        ),
    )
    .unwrap();
    fixture
}

fn verify_root(
    fixture: &ProjectFixture,
    prelude_contract: &[u8],
) -> (Arc<ProjectRevision>, SemanticWorkspaceRevision, ProgramRoot) {
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let semantic: Value = serde_json::from_str(workspace.semantic_program().to_json()).unwrap();
    assert_eq!(
        semantic["payload"]["prelude_digest"],
        framed(
            b"semaprax.semantic-workspace-revision.prelude.digest.v1\0",
            prelude_contract,
        )
    );
    let root = workspace.program_root().unwrap();
    assert_eq!(
        ProgramRoot::replay(
            &workspace,
            root.program_root_digest(),
            root.to_json().as_bytes()
        )
        .unwrap(),
        root
    );
    (revision, workspace, root)
}

#[test]
fn owned_iterator_workspace_binds_payload_cleanup_and_rejects_source_drift() {
    let fixture = fixture("owned-iterator-root", SOURCE);
    let source = semaprax::parse(SOURCE, fixture.path().join("src/app.spx")).unwrap();
    let graph: Value = serde_json::from_str(&semaprax::graph::to_json(&source).unwrap()).unwrap();
    assert_eq!(graph["schema"], "semaprax.graph.v45");
    assert_eq!(
        graph["owned_iterator_payloads"]["yield_owners"],
        json!(["core.iter-step.yield.item", "core.iter-step.yield.rest"])
    );
    assert_eq!(
        graph["owned_iterator_payloads"]["cleanup_schema"],
        "semaprax.cleanup-plan.v13"
    );
    let (_, before, root) = verify_root(
        &fixture,
        include_bytes!("../../fixtures/prelude-v8.contract"),
    );
    let changed = SOURCE.replace("[1u8]", "[2u8]");
    let path = fixture.path().join("src/app.spx");
    std::fs::write(
        &path,
        semaprax::format::canonical(&semaprax::parse(&changed, &path).unwrap()),
    )
    .unwrap();
    let (_, after, next_root) = verify_root(
        &fixture,
        include_bytes!("../../fixtures/prelude-v8.contract"),
    );
    assert_ne!(
        before.semantic_program().digest(),
        after.semantic_program().digest()
    );
    assert!(ProgramRoot::replay(
        &after,
        root.program_root_digest(),
        root.to_json().as_bytes()
    )
    .is_err());
    assert!(ProgramRoot::replay(
        &before,
        next_root.program_root_digest(),
        next_root.to_json().as_bytes()
    )
    .is_err());
}

#[test]
fn owned_iterator_local_done_retains_payload_prelude_without_vec_operations() {
    let source = r#"module fixture.app;
@id("fixture.main") fn main() -> i64 {
    let step = IterStep<Bytes>::Done {};
    match own step { IterStep::Done {} => 0, IterStep::Yield {item,rest} => 1, }
}
@id("fixture.public") fn published() -> i64 { 0 }
"#;
    verify_root(
        &fixture("owned-iterator-done-root", source),
        include_bytes!("../../fixtures/prelude-v8.contract"),
    );
}

#[test]
fn record_iterator_workspace_and_program_root_replay_prelude_v11() {
    let fixture = fixture("owned-record-iterator-root", RECORD_SOURCE);
    let source = semaprax::parse(RECORD_SOURCE, fixture.path().join("src/app.spx")).unwrap();
    let graph: Value = serde_json::from_str(&semaprax::graph::to_json(&source).unwrap()).unwrap();
    assert_eq!(graph["schema"], "semaprax.graph.v67");
    assert_eq!(
        graph["owned_iterator_payloads"]["schema"],
        "semaprax.owned-record-iterator.v3"
    );
    assert_eq!(
        graph["owned_iterator_payloads"]["cleanup_schema"],
        "semaprax.cleanup-plan.v13"
    );
    verify_root(
        &fixture,
        include_bytes!("../../fixtures/prelude-v11.contract"),
    );
}

#[test]
fn record_iterator_and_scalar_vec_renewal_compose_as_graph_v67() {
    let source = RECORD_SOURCE.replace(
        "@id(\"fixture.main\")",
        r#"@id("fixture.renew") fn renew()->i64 {
 let mut values=vec_with_capacity<i64>(1usize);
 let mut i=0;
 while i<1 {values=vec_push<i64>(values,i);i=i+1;0}
 if vec_len<i64>(values)==1usize {0}else{1}
}
@id("fixture.main")"#,
    );
    let parsed = semaprax::check(&source, "record-iterator-vec-renewal.spx").unwrap();
    let graph: Value = serde_json::from_str(&semaprax::graph::to_json(&parsed).unwrap()).unwrap();
    assert_eq!(graph["schema"], "semaprax.graph.v67");
    assert_eq!(
        graph["owned_iterator_payloads"]["schema"],
        "semaprax.owned-record-iterator.v3"
    );
    assert_eq!(
        graph["vec_loop_renewal"]["schema"],
        "semaprax.vec-loop-renewal.v1"
    );
    assert_eq!(
        graph["vec_loop_renewal"]["updates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn imported_record_iterator_workspace_and_program_root_bind_v11_v67() {
    let fixture = imported_record_fixture();
    let revision = fixture.revision();
    let caller = revision
        .sources()
        .iter()
        .find(|source| source.path() == "src/app.spx")
        .unwrap();
    assert_eq!(caller.source_graph_schema(), "semaprax.graph.v67");
    verify_root(
        &fixture,
        include_bytes!("../../fixtures/prelude-v11.contract"),
    );
}
