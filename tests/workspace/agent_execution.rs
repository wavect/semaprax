//! Checked Agent metadata projections; no Agent runtime/provider execution.
#[path = "agent_execution_fixture.rs"]
mod fixture;
use crate::image_project::ProjectFixture;
use semaprax::project::{with_authenticated_project, ProgramRoot};
use serde_json::Value;

fn agent_project(source: &str, spare: Option<&str>) -> ProjectFixture {
    let value = ProjectFixture::new("agent-execution");
    value.write_source("src/app.spx", source);
    value.write_source(
        "src/tests.spx",
        "module fixture.tests; @id(\"fixture.tests.main\") fn main()->i64 {0}",
    );
    if let Some(spare) = spare {
        value.write_source("src/spare.spx", spare);
    }
    let sources = if spare.is_some() {
        "[\"src/app.spx\", \"src/spare.spx\", \"src/tests.spx\"]"
    } else {
        "[\"src/app.spx\", \"src/tests.spx\"]"
    };
    let manifest = format!(
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"fixture.app\"\nsources = {sources}\ntests = [\"fixture.tests\"]\n\n[exports]\nweb = [\"fixture.public\"]\n");
    std::fs::write(value.manifest(), manifest).unwrap();
    value
}

fn managed_graph(project: &ProjectFixture) -> Value {
    let path_set = project.path().join("agent-paths.json");
    std::fs::write(
        &path_set,
        "{\"schema\":\"semaprax.workspace-semantic-path-set.v1\",\"files\":[{\"path\":\"src/app.spx\"},{\"path\":\"src/tests.spx\"}]}\n",
    )
    .unwrap();
    semaprax::semantic_workspace::initialize(project.path(), &path_set).unwrap();
    let graph = semaprax::workspace_graph::snapshot(project.path(), "fixture.app").unwrap();
    serde_json::from_str(graph.to_json()).unwrap()
}
#[test]
fn workspace_v4_preserves_each_dynamic_base_and_exact_source_agent_rows() {
    for version in 1..=3 {
        let source = fixture::workspace_source(true, true);
        let source = if version == 1 {
            source
        } else {
            fixture::protocol(&source, version == 3)
        };
        let workspace = agent_project(&source, None);
        let revision = workspace.revision();
        let project_graph: Value = serde_json::from_str(revision.semantic_graph()).unwrap();
        let managed_graph = managed_graph(&workspace);
        for (graph, family) in [(&project_graph, "project"), (&managed_graph, "workspace")] {
            assert_eq!(
                graph["schema"],
                format!("semaprax.{family}-semantic-graph.v4")
            );
            let section = &graph["agent_execution"];
            assert_eq!(
                section["base_schema"],
                format!("semaprax.{family}-semantic-graph.v{version}")
            );
            assert_eq!(section["authority"], "none");
            let rows = section["agents"].as_array().unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["module"], "fixture.app");
            assert_eq!(rows[0]["path"], "src/app.spx");
            let parsed = semaprax::check(&source, "src/app.spx").unwrap();
            let canonical = semaprax::format::canonical(&parsed);
            let repeated = semaprax::check(&canonical, "src/app.spx").unwrap();
            assert_eq!(semaprax::format::canonical(&repeated), canonical);
            let source_graph: Value =
                serde_json::from_str(&semaprax::graph::to_json(&repeated).unwrap()).unwrap();
            assert_eq!(
                rows[0]["agent"],
                source_graph["agent_execution"]["agents"][0]["agent"]
            );
            assert_eq!(
                rows[0]["operations"],
                source_graph["agent_execution"]["agents"][0]["operations"]
            );
            assert_eq!(
                rows[0]["model_wait"],
                source_graph["agent_execution"]["agents"][0]["model_wait"]
            );
            assert_eq!(rows[0]["operations"].as_array().unwrap().len(), 4);
            if version >= 2 {
                let protocols = &graph["session_protocols"];
                assert_eq!(
                    protocols["base_schema"],
                    format!("semaprax.{family}-semantic-graph.v1")
                );
                assert_eq!(protocols["authority"], "none");
                assert!(!protocols["declarations"].as_array().unwrap().is_empty());
            }
            if version == 3 {
                let follows = &graph["session_protocol_follows"];
                assert_eq!(
                    follows["base_schema"],
                    format!("semaprax.{family}-semantic-graph.v2")
                );
                assert_eq!(follows["authority"], "none");
                assert!(!follows["bindings"].as_array().unwrap().is_empty());
            }
        }
    }
}

#[test]
fn legacy_source_retains_its_base_schema_without_execution_facts() {
    let source = fixture::workspace_source(false, false);
    let workspace = agent_project(&source, None);
    let first = workspace.revision();
    let second = workspace.revision();
    assert_eq!(first.semantic_graph(), second.semantic_graph());
    let graph: Value = serde_json::from_str(first.semantic_graph()).unwrap();
    assert_eq!(graph["schema"], "semaprax.project-semantic-graph.v1");
    assert!(graph.get("agent_execution").is_none());
    let source_graph: Value = serde_json::from_str(
        &semaprax::graph::to_json(&semaprax::check(&source, "src/app.spx").unwrap()).unwrap(),
    )
    .unwrap();
    assert!(source_graph.get("agent_execution").is_none());
    assert_eq!(first.entry_program().agents.len(), 1);
}

#[test]
fn unreachable_opted_in_module_does_not_require_unlinked_agent_functions() {
    let source = "module fixture.app; @id(\"fixture.main\") fn main()->i64 {0} @id(\"fixture.public\") fn published()->i64 {0}";
    let executable_spare = fixture::workspace_source(true, true).replace("fixture.", "spare.");
    let spare = executable_spare.replace("fn main()", "fn spare_entry()");
    let workspace = agent_project(source, Some(&spare));
    let revision = workspace.revision();
    assert!(revision.entry_program().agents.is_empty());
    assert!(!revision
        .entry_program()
        .functions
        .iter()
        .any(|function| function.id.as_str().starts_with("spare.")));
    let graph: Value = serde_json::from_str(revision.semantic_graph()).unwrap();
    // The complete Project source projection retains inert provider facts;
    // the separately checked executable closure above remains empty of them.
    assert_eq!(graph["schema"], "semaprax.project-semantic-graph.v4");
    let section = &graph["agent_execution"];
    assert_eq!(section["base_schema"], "semaprax.project-semantic-graph.v1");
    assert_eq!(section["authority"], "none");
    let rows = section["agents"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["module"], "spare.app");
    assert_eq!(rows[0]["path"], "src/spare.spx");
    let parsed = semaprax::check(&executable_spare, "src/spare.spx").unwrap();
    let source_graph: Value =
        serde_json::from_str(&semaprax::graph::to_json(&parsed).unwrap()).unwrap();
    let expected = &source_graph["agent_execution"]["agents"][0];
    for key in ["agent", "operations", "model_wait"] {
        assert_eq!(rows[0][key], expected[key]);
    }
    let managed = managed_graph(&workspace);
    assert_eq!(managed["schema"], "semaprax.workspace-semantic-graph.v1");
    assert!(managed.get("agent_execution").is_none());
    // The provider contributes checked schema data, never executable roots.
    let contracts = revision.agent_interaction_contract_facts().unwrap();
    let provider = contracts.fact("spare.agent").unwrap();
    let proposal = semaprax::project::compile_source_agent_proposal_schema(
        &executable_spare,
        "src/spare.spx",
        "spare.agent",
    )
    .unwrap();
    let observation = semaprax::agent_observation::compile_source_agent_observation_schema(
        &executable_spare,
        "src/spare.spx",
        "spare.agent",
    )
    .unwrap();
    assert_eq!(
        provider.proposal_schema(),
        proposal.schema().canonical_json()
    );
    assert_eq!(
        provider.observation_schema(),
        observation.schema().canonical_json()
    );
    assert_eq!(
        provider.proposal_type_revision(),
        proposal.schema().proposal_type_revision()
    );
    assert_eq!(
        provider.observation_type_revision(),
        observation.schema().observation_type_revision()
    );
    let invalid = spare.replace(
        "@id(\"spare.agent.type.proposal.value\") value:i64,",
        "@id(\"spare.agent.type.proposal.value\") value:Bytes,",
    );
    assert_ne!(invalid, spare);
    workspace.write_source("src/spare.spx", &invalid);
    let errors = with_authenticated_project(&workspace.manifest(), |snapshot| {
        Ok(snapshot.retain_revision())
    })
    .err()
    .expect("owned Proposal leaf must retain the SDK refusal");
    assert!(
        errors.iter().any(|error| error.code == "SPX-G548"),
        "{errors:?}"
    );
}

#[test]
fn program_root_binds_helper_and_body_metadata_but_semantic_program_ignores_comments() {
    let source = fixture::workspace_source(true, true);
    let workspace = agent_project(&source, None);
    let original = workspace.revision().canonical_workspace_revision().unwrap();
    let root = original.program_root().unwrap();
    for changed in [
        source.replace(
            "propose = \"fixture.wait\"",
            "propose = \"fixture.wait.other\"",
        ),
        source.replace("value + 1", "value + 2"),
    ] {
        assert_ne!(changed, source);
        workspace.write_source("src/app.spx", &changed);
        let changed = workspace.revision().canonical_workspace_revision().unwrap();
        assert_ne!(
            original.semantic_program().digest(),
            changed.semantic_program().digest()
        );
        assert!(ProgramRoot::replay(
            &changed,
            root.program_root_digest(),
            root.to_json().as_bytes()
        )
        .is_err());
    }
    workspace.write_source("src/app.spx", &source);
    let path = workspace.path().join("src/app.spx");
    let canonical = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, format!("// source-only comment\n{canonical}")).unwrap();
    let commented = workspace.revision().canonical_workspace_revision().unwrap();
    assert_eq!(
        original.semantic_program().digest(),
        commented.semantic_program().digest()
    );
    assert_ne!(
        root.program_root_digest(),
        commented.program_root().unwrap().program_root_digest()
    );
}

#[test]
fn web_observe_subset_omits_opted_in_metadata_and_keeps_legacy_inventory() {
    for embedded in [false, true] {
        let workspace = agent_project(&fixture::workspace_source(embedded, embedded), None);
        let path = workspace.manifest();
        let manifest = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            path,
            manifest.replace("fixture.public", "fixture.agent.fn.observe"),
        )
        .unwrap();
        let revision = workspace.revision();
        let web = revision.public_api_program();
        assert!(web
            .functions
            .iter()
            .any(|function| function.id.as_str() == "fixture.agent.fn.observe"));
        assert!(!web
            .functions
            .iter()
            .any(|function| function.id.as_str() == "fixture.agent.fn.initialize"));
        assert_eq!(web.agents.len(), usize::from(!embedded));
        assert_eq!(revision.entry_program().agents.len(), 1);
    }
}

#[test]
fn unreachable_agent_duplicate_identity_is_checked_before_selection() {
    let source = fixture::workspace_source(true, true);
    let spare = fixture::workspace_source(true, true)
        .replace("fixture.", "spare.")
        .replace("@id(\"spare.agent\")", "@id(\"fixture.agent\")");
    let workspace = agent_project(&source, Some(&spare));
    let errors = with_authenticated_project(&workspace.manifest(), |_| Ok(())).unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-G559"),
        "{errors:?}"
    );
}

#[test]
fn scalar_entry_reuses_checked_empty_inventory_and_retains_source_agents() {
    let plain = "module fixture.app; @id(\"fixture.main\") fn main()->i64 {0} @id(\"fixture.public\") fn published()->i64 {0}";
    for (source, expected) in [
        (plain.to_owned(), 0),
        (fixture::workspace_source(true, true), 1),
    ] {
        let workspace = agent_project(&source, None);
        let first = workspace.revision();
        let second = workspace.revision();
        let entry = first.entry_program();
        assert_eq!(entry.agents.len(), expected);
        assert!(semaprax::hir::validate(entry).is_ok());
        assert_eq!(first.semantic_graph(), second.semantic_graph());
        if expected == 1 {
            assert_eq!(entry.agents[0].stable_id.as_str(), "fixture.agent");
            // Replaying the existing validator still catches malformed agent
            // inventories. The source-bearing route must retain that check.
            let mut duplicate = entry.clone();
            duplicate.agents.push(duplicate.agents[0].clone());
            assert!(semaprax::hir::validate(&duplicate).is_err());
        }
    }
}
