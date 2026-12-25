use crate::image_project::ProjectFixture;
use std::sync::Arc;

use crate::diagnostic::assert_code;
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    ProjectCandidate, ProjectRevision, ProjectSemanticImage, SemanticChange, SemanticQuery,
    SemanticTransaction, SemanticTransactionAddContract, SemanticTransactionAddDeclaration,
    SemanticTransactionArtifacts, SemanticTransactionRenameDisplayName,
    SemanticTransactionReplaceBlock, SemanticWorkspaceService, SemanticWorkspaceSnapshot,
    MAX_SEMANTIC_TRANSACTION_BYTES, SEMANTIC_TRANSACTION_EVIDENCE_SCHEMA,
    SEMANTIC_TRANSACTION_IMPACT_SCHEMA, SEMANTIC_TRANSACTION_RESULT_SCHEMA,
    SEMANTIC_TRANSACTION_REVIEW_SCHEMA, SEMANTIC_TRANSACTION_SCHEMA,
};
use serde_json::{json, Value};

fn calculator_fixture() -> ProjectFixture {
    ProjectFixture::calculator_named("universal-semantic-transaction-v1")
}

fn transaction(revision: &ProjectRevision) -> SemanticTransaction {
    let workspace = revision.canonical_workspace_revision().unwrap();
    SemanticTransaction::rename_display_name(
        workspace.workspace_revision(),
        SemanticTransactionRenameDisplayName::new("calculator.add", "add", "sum"),
    )
    .unwrap()
}

/// A law names the function by its ID, so its source keeps every byte.
#[test]
fn a_function_with_laws_can_be_renamed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/native-law-project");
    let revision =
        semaprax::project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            Ok(snapshot.retain_revision())
        })
        .unwrap();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let transaction = SemanticTransaction::rename_display_name(
        workspace.workspace_revision(),
        SemanticTransactionRenameDisplayName::new("native-law.add", "add", "plus"),
    )
    .unwrap();
    let artifacts = transaction.validate(Arc::clone(&revision)).unwrap();
    let after = artifacts.candidate().revision();
    let text = |revision: &ProjectRevision, path: &str| {
        let mut sources = revision.sources().iter();
        let source = sources.find(|source| source.path() == path).unwrap();
        source.source().to_owned()
    };
    assert_eq!(text(after, "src/LAWS.spx"), text(&revision, "src/LAWS.spx"));
    assert!(text(after, "src/core.spx").contains("fn plus(left"));
}

#[test]
fn rename_display_name_is_deterministic_authority_free_and_candidate_equivalent() {
    let fixture = calculator_fixture();
    let disk_before = fixture.inventory();
    let revision = fixture.revision();
    let project_before = revision.project_revision().to_owned();
    let workspace_before = revision.workspace_revision().to_owned();
    let graph_before = revision.semantic_graph().to_owned();
    let image_before =
        ProjectSemanticImage::derive(Arc::clone(&revision), revision.project_revision())
            .unwrap()
            .to_json()
            .to_owned();
    let source_before = revision
        .sources()
        .iter()
        .map(|source| source.source().to_owned())
        .collect::<Vec<_>>();
    let transaction = transaction(&revision);
    let parsed = SemanticTransaction::from_json(transaction.to_json().as_bytes()).unwrap();
    assert_eq!(parsed.to_json(), transaction.to_json());
    assert_eq!(
        serde_json::from_str::<Value>(transaction.to_json()).unwrap()["schema"],
        SEMANTIC_TRANSACTION_SCHEMA
    );

    let artifacts = transaction.validate(Arc::clone(&revision)).unwrap();
    let repeated = transaction.validate(Arc::clone(&revision)).unwrap();
    assert_eq!(artifacts.impact(), repeated.impact());
    assert_eq!(artifacts.review(), repeated.review());
    assert_eq!(artifacts.result(), repeated.result());
    assert_eq!(artifacts.evidence(), repeated.evidence());
    assert_eq!(
        serde_json::from_str::<Value>(artifacts.impact()).unwrap()["schema"],
        SEMANTIC_TRANSACTION_IMPACT_SCHEMA
    );
    assert_eq!(
        serde_json::from_str::<Value>(artifacts.review()).unwrap()["schema"],
        SEMANTIC_TRANSACTION_REVIEW_SCHEMA
    );
    let result: Value = serde_json::from_str(artifacts.result()).unwrap();
    assert_eq!(result["schema"], SEMANTIC_TRANSACTION_RESULT_SCHEMA);
    assert_eq!(
        result["authority"],
        json!({"commit_performed":false,"granted":false})
    );
    assert_eq!(result["source_review"]["source_authority"], false);
    assert_eq!(
        serde_json::from_str::<Value>(artifacts.evidence()).unwrap()["schema"],
        SEMANTIC_TRANSACTION_EVIDENCE_SCHEMA
    );

    let direct_open =
        ProjectCandidate::open(Arc::clone(&revision), revision.project_revision()).unwrap();
    let direct_change = SemanticChange::new(
        revision.project_revision(),
        &json!({
            "kind":"rename_declaration", "target":"calculator.add", "name":"sum"
        }),
    )
    .unwrap();
    let direct = direct_open
        .apply(direct_open.candidate_digest(), &direct_change)
        .unwrap();
    assert_eq!(artifacts.candidate().to_json(), direct.to_json());
    assert_eq!(
        artifacts.candidate().candidate_digest(),
        direct.candidate_digest()
    );
    let replay = SemanticTransaction::replay(
        Arc::clone(&revision),
        transaction.to_json().as_bytes(),
        artifacts.evidence().as_bytes(),
    )
    .unwrap();
    assert_eq!(replay.result(), artifacts.result());

    assert_eq!(revision.project_revision(), project_before);
    assert_eq!(revision.workspace_revision(), workspace_before);
    assert_eq!(revision.semantic_graph(), graph_before);
    assert_eq!(
        ProjectSemanticImage::derive(Arc::clone(&revision), revision.project_revision())
            .unwrap()
            .to_json(),
        image_before
    );
    assert_eq!(
        revision
            .sources()
            .iter()
            .map(|source| source.source().to_owned())
            .collect::<Vec<_>>(),
        source_before
    );
    assert_eq!(fixture.inventory(), disk_before);
}

#[test]
fn stale_old_value_base_and_reminted_evidence_fail_closed() {
    let fixture = calculator_fixture();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let stale_base = SemanticTransaction::rename_display_name(
        &format!("sha256:{}", "0".repeat(64)),
        SemanticTransactionRenameDisplayName::new("calculator.add", "add", "sum"),
    )
    .unwrap();
    assert_code(stale_base.validate(Arc::clone(&revision)), "SPX-G527");
    let stale_old = SemanticTransaction::rename_display_name(
        workspace.workspace_revision(),
        SemanticTransactionRenameDisplayName::new("calculator.add", "plus", "sum"),
    )
    .unwrap();
    assert_code(stale_old.validate(Arc::clone(&revision)), "SPX-G527");
    let main = SemanticTransaction::rename_display_name(
        workspace.workspace_revision(),
        SemanticTransactionRenameDisplayName::new("calculator.app.main", "main", "start"),
    )
    .unwrap();
    assert_code(main.validate(Arc::clone(&revision)), "SPX-G525");

    let transaction = transaction(&revision);
    let artifacts = transaction.validate(Arc::clone(&revision)).unwrap();
    let mut evidence: Value = serde_json::from_str(artifacts.evidence()).unwrap();
    evidence["artifacts"]["result"]["value"]["authority"]["granted"] = json!(true);
    let mut reminted = serde_json::to_string(&evidence).unwrap();
    reminted.push('\n');
    assert_code(
        SemanticTransaction::replay(
            Arc::clone(&revision),
            transaction.to_json().as_bytes(),
            reminted.as_bytes(),
        ),
        "SPX-G527",
    );

    let noncanonical = transaction.to_json().trim_end().as_bytes();
    assert_code(SemanticTransaction::from_json(noncanonical), "SPX-G525");
    let mut elevated: Value = serde_json::from_str(transaction.to_json()).unwrap();
    elevated["requested_authority"] = json!("publish");
    let mut elevated = serde_json::to_string(&elevated).unwrap();
    elevated.push('\n');
    assert_code(
        SemanticTransaction::from_json(elevated.as_bytes()),
        "SPX-G525",
    );
    assert_code(
        SemanticTransaction::from_json(&vec![b' '; MAX_SEMANTIC_TRANSACTION_BYTES + 1]),
        "SPX-G526",
    );
}

/// `src/core.spx` owns `calculator.add`, so each operation rewrites it. Every
/// comment outside replaced text stays, in its place (#3034).
#[test]
fn every_v1_operation_keeps_the_comments_of_the_source_it_rewrites() {
    let fixture = calculator_fixture();
    let core = fixture.path().join("src/core.spx");
    let source = std::fs::read_to_string(&core).unwrap();
    let source = format!("// retained human note\n{source}")
        .replacen(
            "    left + right\n",
            "    // the sum\n    left + right\n",
            1,
        )
        .replacen(
            "@id(\"calculator.subtract\")",
            "// subtracts\n@id(\"calculator.subtract\")",
            1,
        );
    assert!(source.contains("// the sum") && source.contains("// subtracts"));
    std::fs::write(&core, &source).unwrap();
    let revision = fixture.revision();
    let after = |artifacts: SemanticTransactionArtifacts| {
        artifacts
            .candidate()
            .revision()
            .sources()
            .iter()
            .find(|source| source.path() == "src/core.spx")
            .unwrap()
            .source()
            .to_owned()
    };
    let renamed = transaction(&revision)
        .validate(Arc::clone(&revision))
        .unwrap();
    assert_eq!(after(renamed), source.replacen("fn add(", "fn sum(", 1));

    let workspace = revision.canonical_workspace_revision().unwrap();
    let contract = SemanticTransaction::add_contract(
        workspace.workspace_revision(),
        SemanticTransactionAddContract::new(
            "calculator.add",
            json!({"ensures":[],"requires":[]}),
            "requires",
            nonnegative_left(),
        ),
    )
    .unwrap()
    .validate(Arc::clone(&revision))
    .unwrap();
    let contract = after(contract);
    assert!(contract.contains("    requires left >= 0\n{\n    // the sum\n    left + right\n}"));
    assert_eq!(contract.matches("// ").count(), 3);

    // The comment inside the replaced block goes with it.
    let block = SemanticTransaction::replace_block(
        workspace.workspace_revision(),
        SemanticTransactionReplaceBlock::new(
            "calculator.add",
            "{\n    // the sum\n    left + right\n}",
            replacement_block(),
        ),
    )
    .unwrap()
    .validate(revision)
    .unwrap();
    let block = after(block);
    assert!(!block.contains("// the sum"));
    assert!(block.starts_with("// retained human note\n") && block.contains("// subtracts\n"));
}

/// Issue #274: a comment in a source the operation never rewrites must not
/// refuse the transaction, and the candidate must carry that source's exact
/// base bytes rather than a re-derived, comment-stripped projection.
///
/// `src/app.spx` imports `calculator.add` by `@id` under a local alias, so a
/// display-name rename of that function changes `src/core.spx` only. Before
/// this fix `ProjectCandidate::apply`'s `materialize` step re-derived
/// *every* source through the canonical formatter, which is why the
/// precondition had to span the whole workspace -- and why it was
/// unsatisfiable for any project depending on a commented compiler-bundled
/// package, whose source no project can edit.
#[test]
fn a_comment_outside_the_rewritten_source_is_admitted_and_preserved_verbatim() {
    let fixture = calculator_fixture();
    let app = fixture.path().join("src/app.spx");
    let commented = format!(
        "// retained human note\n{}",
        std::fs::read_to_string(&app).unwrap()
    );
    std::fs::write(&app, &commented).unwrap();
    let revision = fixture.revision();
    let base_app = revision
        .sources()
        .iter()
        .find(|source| source.path().ends_with("app.spx"))
        .expect("the fixture carries app.spx")
        .source()
        .to_owned();
    assert!(
        base_app.contains("// retained human note"),
        "the fixture must really carry a comment outside the rewritten source"
    );

    transaction(&revision)
        .validate(Arc::clone(&revision))
        .expect("a comment outside the rewritten source must not refuse the rename");

    let open = ProjectCandidate::open(Arc::clone(&revision), revision.project_revision()).unwrap();
    let change = SemanticChange::new(
        revision.project_revision(),
        &json!({"kind":"rename_declaration", "name":"sum", "target":"calculator.add"}),
    )
    .unwrap();
    let candidate = open.apply(open.candidate_digest(), &change).unwrap();
    let candidate_app = candidate
        .revision()
        .sources()
        .iter()
        .find(|source| source.path().ends_with("app.spx"))
        .expect("the candidate carries app.spx")
        .source()
        .to_owned();
    assert_eq!(
        candidate_app, base_app,
        "an untouched source must keep its exact base bytes, comments included"
    );
    let candidate_core = candidate
        .revision()
        .sources()
        .iter()
        .find(|source| source.path().ends_with("core.spx"))
        .expect("the candidate carries core.spx")
        .source()
        .to_owned();
    assert!(
        candidate_core.contains("fn sum("),
        "the rewritten source must still carry the rename"
    );
}

/// Appends `one`, `two` and a caller whose body is `caller_body` to the
/// fixture's `src/core.spx` and returns the resulting revision.
fn capture_fixture(caller_body: &str) -> (ProjectFixture, Arc<ProjectRevision>) {
    let fixture = calculator_fixture();
    let core = fixture.path().join("src/core.spx");
    let mut source = std::fs::read_to_string(&core).unwrap();
    source.push_str(&format!(
        "\n@id(\"calculator.one\")\nfn one() -> i64\n{{\n    1\n}}\n\n\
         @id(\"calculator.two\")\nfn two() -> i64\n{{\n    2\n}}\n\n\
         @id(\"calculator.caller\")\nfn caller() -> i64\n{{\n{caller_body}\n}}\n"
    ));
    std::fs::write(&core, source).unwrap();
    let revision = fixture.revision();
    (fixture, revision)
}

fn rename_one(revision: &ProjectRevision, to: &str) -> SemanticTransaction {
    let workspace = revision.canonical_workspace_revision().unwrap();
    SemanticTransaction::rename_display_name(
        workspace.workspace_revision(),
        SemanticTransactionRenameDisplayName::new("calculator.one", "one", to),
    )
    .unwrap()
}

fn assert_capture_refused<T>(result: Result<T, Vec<Diagnostic>>) {
    match result {
        Ok(_) => panic!("a rename that retargets a call in `calculator.caller` was admitted"),
        Err(errors) => assert!(
            errors.iter().any(|error| {
                error.code == "SPX-G111" && error.message.contains("calculator.caller")
            }),
            "{errors:?}"
        ),
    }
}

/// `rename_declaration` rewrites calls by module binding name. Renaming `one`
/// to `f` beside `let f = two;` would turn `one() * 10 + f()` into
/// `f() * 10 + f()`, and renaming `one` while a call `one()` resolves to a
/// same-named local value would retarget that call to the renamed function.
/// Both must refuse as SPX-G111 through the semantic transaction and the
/// candidate API, without touching the Project files.
#[test]
fn rename_display_name_refuses_a_call_captured_by_or_from_a_local_value() {
    let (fixture, revision) = capture_fixture("    let f = two;\n    one() * 10 + f()");
    let disk_before = fixture.inventory();
    assert_capture_refused(rename_one(&revision, "f").validate(Arc::clone(&revision)));
    let open = ProjectCandidate::open(Arc::clone(&revision), revision.project_revision()).unwrap();
    let change = SemanticChange::new(
        revision.project_revision(),
        &json!({"kind":"rename_declaration", "name":"f", "target":"calculator.one"}),
    )
    .unwrap();
    assert_capture_refused(open.apply(open.candidate_digest(), &change));
    rename_one(&revision, "uno")
        .validate(Arc::clone(&revision))
        .expect("a rename no local value captures stays admitted");
    let change = SemanticChange::new(
        revision.project_revision(),
        &json!({"kind":"rename_declaration", "name":"uno", "target":"calculator.one"}),
    )
    .unwrap();
    let candidate = open.apply(open.candidate_digest(), &change).unwrap();
    assert!(candidate
        .revision()
        .sources()
        .iter()
        .any(|source| source.source().contains("uno() * 10 + f()")));
    assert_eq!(disk_before, fixture.inventory());

    let (fixture, revision) = capture_fixture("    let one = two;\n    one()");
    let disk_before = fixture.inventory();
    assert_capture_refused(rename_one(&revision, "uno").validate(Arc::clone(&revision)));
    assert_eq!(disk_before, fixture.inventory());
}

fn replacement_block() -> Value {
    json!({
        "kind":"binary", "op":"-",
        "left":{"kind":"place","name":"left"},
        "right":{"kind":"place","name":"right"}
    })
}

#[test]
fn replace_block_preserves_source_outside_the_selected_span_and_exact_replays() {
    let fixture = calculator_fixture();
    let disk_before = fixture.inventory();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let transaction = SemanticTransaction::replace_block(
        workspace.workspace_revision(),
        SemanticTransactionReplaceBlock::new(
            "calculator.add",
            "{\n    left + right\n}",
            replacement_block(),
        ),
    )
    .unwrap();
    assert_eq!(
        SemanticTransaction::from_json(transaction.to_json().as_bytes())
            .unwrap()
            .to_json(),
        transaction.to_json()
    );

    let artifacts = transaction.validate(Arc::clone(&revision)).unwrap();
    let result: Value = serde_json::from_str(artifacts.result()).unwrap();
    assert_eq!(result["operation_results"][0]["kind"], "replace_block");
    assert_eq!(
        result["operation_results"][0]["new_block"],
        "{\n    left - right\n}"
    );
    let review: Value = serde_json::from_str(artifacts.review()).unwrap();
    assert_eq!(
        review["review"]["source_outside_selected_block_preserved"],
        true
    );

    let direct_open =
        ProjectCandidate::open(Arc::clone(&revision), revision.project_revision()).unwrap();
    let direct_change = SemanticChange::new(
        revision.project_revision(),
        &json!({
            "kind":"replace_function_body",
            "target":"calculator.add",
            "body":replacement_block(),
        }),
    )
    .unwrap();
    let direct = direct_open
        .apply(direct_open.candidate_digest(), &direct_change)
        .unwrap();
    assert_eq!(artifacts.candidate().to_json(), direct.to_json());
    assert_eq!(
        SemanticTransaction::replay(
            Arc::clone(&revision),
            transaction.to_json().as_bytes(),
            artifacts.evidence().as_bytes(),
        )
        .unwrap()
        .result(),
        artifacts.result()
    );
    assert_eq!(fixture.inventory(), disk_before);
}

#[test]
fn replace_block_rejects_stale_old_source_and_malformed_replacements() {
    let fixture = calculator_fixture();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let stale = SemanticTransaction::replace_block(
        workspace.workspace_revision(),
        SemanticTransactionReplaceBlock::new(
            "calculator.add",
            "{\n    left - right\n}",
            replacement_block(),
        ),
    )
    .unwrap();
    assert_code(stale.validate(Arc::clone(&revision)), "SPX-G527");
    assert_code(
        SemanticTransaction::replace_block(
            workspace.workspace_revision(),
            SemanticTransactionReplaceBlock::new(
                "calculator.add",
                "{\n    left + right\n}",
                json!({"value":0}),
            ),
        ),
        "SPX-G525",
    );
}

fn nonnegative_left() -> Value {
    json!({
        "kind":"binary", "op":">=",
        "left":{"kind":"place","name":"left"},
        "right":{"kind":"i64","value":0}
    })
}

fn added_declaration() -> Value {
    json!({
        "id":"calculator.increment", "name":"increment",
        "parameters":[{"mode":"value","name":"value","type":"i64"}],
        "return_type":"i64", "effects":[], "requires":[], "ensures":[],
        "body":{"kind":"call","target":"calculator.add","arguments":[
            {"kind":"place","name":"value"},{"kind":"i64","value":1}
        ]}
    })
}

fn expected_old_module(revision: Arc<ProjectRevision>, target: &str) -> Value {
    let service = SemanticWorkspaceService::open(revision).unwrap();
    let workspace = service.active_generation().workspace_revision();
    let query = SemanticQuery::available_operations(workspace, target).unwrap();
    let result = service.query(query.to_json().as_bytes()).unwrap();
    let payload: Value = serde_json::from_str(result.payload()).unwrap();
    payload["operations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|operation| operation["kind"] == "add_declaration")
        .unwrap()["expected_old_module"]
        .clone()
}

#[test]
fn add_declaration_authenticates_the_module_and_preserves_source_outside_one_insertion() {
    let fixture = calculator_fixture();
    let disk_before = fixture.inventory();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let old_module = expected_old_module(Arc::clone(&revision), "calculator.add");
    let transaction = SemanticTransaction::add_declaration(
        workspace.workspace_revision(),
        SemanticTransactionAddDeclaration::new(
            "calculator.add",
            old_module.clone(),
            added_declaration(),
        ),
    )
    .unwrap();
    assert_eq!(
        SemanticTransaction::from_json(transaction.to_json().as_bytes())
            .unwrap()
            .to_json(),
        transaction.to_json()
    );
    let artifacts = transaction.validate(Arc::clone(&revision)).unwrap();
    let result: Value = serde_json::from_str(artifacts.result()).unwrap();
    assert_eq!(result["operation_results"][0]["kind"], "add_declaration");
    assert_eq!(
        result["operation_results"][0]["added_identity_inventory"],
        json!(["calculator.increment"])
    );
    assert_eq!(result["operation_results"][0]["old_module"], old_module);
    let review: Value = serde_json::from_str(artifacts.review()).unwrap();
    assert_eq!(review["review"]["exact_old_module_precondition"], true);
    assert_eq!(
        review["review"]["source_outside_added_declaration_preserved"],
        true
    );

    let direct_open =
        ProjectCandidate::open(Arc::clone(&revision), revision.project_revision()).unwrap();
    let direct_change = SemanticChange::new(
        revision.project_revision(),
        &json!({
            "kind":"add_declaration", "target":"calculator.add",
            "declaration":added_declaration(),
        }),
    )
    .unwrap();
    let direct = direct_open
        .apply(direct_open.candidate_digest(), &direct_change)
        .unwrap();
    assert_eq!(artifacts.candidate().to_json(), direct.to_json());
    assert_eq!(
        SemanticTransaction::replay(
            Arc::clone(&revision),
            transaction.to_json().as_bytes(),
            artifacts.evidence().as_bytes(),
        )
        .unwrap()
        .result(),
        artifacts.result()
    );
    assert_eq!(fixture.inventory(), disk_before);
}

#[test]
fn add_declaration_rejects_stale_module_and_project_wide_identity_collision() {
    let fixture = calculator_fixture();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let mut old_module = expected_old_module(Arc::clone(&revision), "calculator.add");
    old_module["source_digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    let stale = SemanticTransaction::add_declaration(
        workspace.workspace_revision(),
        SemanticTransactionAddDeclaration::new("calculator.add", old_module, added_declaration()),
    )
    .unwrap();
    assert_code(stale.validate(Arc::clone(&revision)), "SPX-G527");

    let old_module = expected_old_module(Arc::clone(&revision), "calculator.add");
    let mut collision = added_declaration();
    collision["id"] = json!("calculator.app.main");
    let collision = SemanticTransaction::add_declaration(
        workspace.workspace_revision(),
        SemanticTransactionAddDeclaration::new("calculator.add", old_module, collision),
    )
    .unwrap();
    assert_code(collision.validate(revision), "SPX-G525");
}

#[test]
fn add_declaration_allows_main_as_an_unchanged_module_anchor() {
    let fixture = calculator_fixture();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let old_module = expected_old_module(Arc::clone(&revision), "calculator.app.main");
    let declaration = json!({
        "id":"calculator.app.constant", "name":"constant", "parameters":[],
        "return_type":"i64", "effects":[], "requires":[], "ensures":[],
        "body":{"kind":"i64","value":1}
    });
    let transaction = SemanticTransaction::add_declaration(
        workspace.workspace_revision(),
        SemanticTransactionAddDeclaration::new("calculator.app.main", old_module, declaration),
    )
    .unwrap();
    let artifacts = transaction.validate(revision).unwrap();
    let result: Value = serde_json::from_str(artifacts.result()).unwrap();
    assert_eq!(
        result["operation_results"][0]["target"],
        "calculator.app.main"
    );
    assert_eq!(
        result["operation_results"][0]["added_identity_inventory"],
        json!(["calculator.app.constant"])
    );
}

#[test]
fn add_contract_exactly_appends_a_typed_predicate_and_replays_without_writes() {
    let fixture = calculator_fixture();
    let disk_before = fixture.inventory();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let old_contract = json!({"ensures":[],"requires":[]});
    let transaction = SemanticTransaction::add_contract(
        workspace.workspace_revision(),
        SemanticTransactionAddContract::new(
            "calculator.add",
            old_contract.clone(),
            "requires",
            nonnegative_left(),
        ),
    )
    .unwrap();
    assert_eq!(
        SemanticTransaction::from_json(transaction.to_json().as_bytes())
            .unwrap()
            .to_json(),
        transaction.to_json()
    );
    let artifacts = transaction.validate(Arc::clone(&revision)).unwrap();
    let result: Value = serde_json::from_str(artifacts.result()).unwrap();
    assert_eq!(result["operation_results"][0]["kind"], "add_contract");
    assert_eq!(result["operation_results"][0]["old_contract"], old_contract);
    assert_eq!(
        result["operation_results"][0]["new_contract"],
        json!({"ensures":[],"requires":["left >= 0"]})
    );
    let review: Value = serde_json::from_str(artifacts.review()).unwrap();
    assert_eq!(review["review"]["exact_old_contract_precondition"], true);
    assert_eq!(
        review["review"]["source_outside_added_clause_preserved"],
        true
    );

    let direct_open =
        ProjectCandidate::open(Arc::clone(&revision), revision.project_revision()).unwrap();
    let direct_change = SemanticChange::new(
        revision.project_revision(),
        &json!({
            "kind":"add_contract", "target":"calculator.add",
            "phase":"requires", "predicate":nonnegative_left(),
        }),
    )
    .unwrap();
    let direct = direct_open
        .apply(direct_open.candidate_digest(), &direct_change)
        .unwrap();
    assert_eq!(artifacts.candidate().to_json(), direct.to_json());
    assert_eq!(
        SemanticTransaction::replay(
            Arc::clone(&revision),
            transaction.to_json().as_bytes(),
            artifacts.evidence().as_bytes(),
        )
        .unwrap()
        .result(),
        artifacts.result()
    );
    assert_eq!(fixture.inventory(), disk_before);
}

#[test]
fn add_contract_rejects_stale_inventory_bad_phase_and_non_boolean_predicate() {
    let fixture = calculator_fixture();
    let revision = fixture.revision();
    let workspace = revision.canonical_workspace_revision().unwrap();
    let stale = SemanticTransaction::add_contract(
        workspace.workspace_revision(),
        SemanticTransactionAddContract::new(
            "calculator.add",
            json!({"ensures":[],"requires":["left >= 0"]}),
            "requires",
            nonnegative_left(),
        ),
    )
    .unwrap();
    assert_code(stale.validate(Arc::clone(&revision)), "SPX-G527");
    assert_code(
        SemanticTransaction::add_contract(
            workspace.workspace_revision(),
            SemanticTransactionAddContract::new(
                "calculator.add",
                json!({"ensures":[],"requires":[]}),
                "during",
                json!({"kind":"bool","value":true}),
            ),
        ),
        "SPX-G525",
    );
    let non_boolean = SemanticTransaction::add_contract(
        workspace.workspace_revision(),
        SemanticTransactionAddContract::new(
            "calculator.add",
            json!({"ensures":[],"requires":[]}),
            "ensures",
            json!({"kind":"i64","value":1}),
        ),
    )
    .unwrap();
    assert!(non_boolean.validate(revision).is_err());
}

/// One command asks a snapshot, which has no module cache to fill.
#[test]
fn a_one_shot_snapshot_gives_the_artifacts_of_a_service() {
    let revision = calculator_fixture().revision();
    let bytes = transaction(&revision).to_json().to_owned();
    let view = SemanticWorkspaceSnapshot::derive(Arc::clone(&revision)).unwrap();
    let service = SemanticWorkspaceService::open(revision).unwrap();
    assert_eq!(
        view.workspace_revision(),
        service.active_generation().workspace_revision()
    );
    let expected = service.validate_transaction(bytes.as_bytes()).unwrap();
    let artifacts = view.validate_transaction(bytes.as_bytes()).unwrap();
    assert_eq!(artifacts.evidence(), expected.evidence());

    let digest = artifacts.candidate().candidate_digest();
    let receipt = view.patch_receipt(bytes.as_bytes(), digest).unwrap();
    let held = service.patch_receipt(bytes.as_bytes(), digest).unwrap();
    assert_eq!(receipt, held);
    assert_eq!(
        view.verify_patch_receipt(bytes.as_bytes(), digest, receipt.as_bytes())
            .unwrap(),
        service
            .verify_patch_receipt(bytes.as_bytes(), digest, receipt.as_bytes())
            .unwrap()
    );
}
