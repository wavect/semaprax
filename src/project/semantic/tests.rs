use crate::project::test_fixture::calculator;

use super::*;
use crate::project::with_authenticated_project;
use crate::workspace_analysis::{
    WorkspaceAnalysisDirection, WorkspaceContextOptions, WorkspaceImpactOptions,
};

#[test]
fn retained_project_graph_and_context_are_project_bound_and_deterministic() {
    let fixture = calculator("project-semantic-unit");
    let manifest = fixture.join("semaprax.toml");
    let first = with_authenticated_project(&manifest, |snapshot| {
        let graph = snapshot.semantic_graph().to_owned();
        let context = snapshot.semantic_context(
            WorkspaceAnalysisTargetKind::Declaration,
            "calculator.add",
            WorkspaceContextOptions::new(WorkspaceAnalysisDirection::Both, 4, 1024 * 1024, 1024)
                .unwrap(),
        )?;
        Ok((graph, context))
    })
    .unwrap();
    let second = with_authenticated_project(&manifest, |snapshot| {
        Ok((
            snapshot.semantic_graph().to_owned(),
            snapshot.semantic_context(
                WorkspaceAnalysisTargetKind::Declaration,
                "calculator.add",
                WorkspaceContextOptions::default(),
            )?,
        ))
    })
    .unwrap();
    assert_eq!(first, second);
    let graph: serde_json::Value = serde_json::from_str(&first.0).unwrap();
    assert_eq!(graph["schema"], PROJECT_SEMANTIC_GRAPH_SCHEMA);
    assert_eq!(graph["project_schema"], "semaprax.project.v1");
    assert!(graph.get("workspace_manifest_schema").is_none());
    assert_eq!(graph["modules"].as_array().unwrap().len(), 3);
    let context: serde_json::Value = serde_json::from_str(&first.1).unwrap();
    assert_eq!(context["schema"], PROJECT_SEMANTIC_CONTEXT_SCHEMA);
    assert_eq!(context["project_revision"], graph["project_revision"]);
    assert_eq!(context["project_graph_digest"], graph["graph_digest"]);

    let truncated = with_authenticated_project(&manifest, |snapshot| {
        snapshot.semantic_context(
            WorkspaceAnalysisTargetKind::Declaration,
            "calculator.tests.main",
            WorkspaceContextOptions::new(WorkspaceAnalysisDirection::Both, 4, 1024 * 1024, 1)
                .unwrap(),
        )
    })
    .unwrap();
    let truncated: serde_json::Value = serde_json::from_str(&truncated).unwrap();
    assert_eq!(truncated["truncation"]["truncated"], true);
    assert!(!truncated["frontier"].as_array().unwrap().is_empty());
}

#[test]
fn request_boundary_absorbs_final_recheck_invalidation_before_later_action() {
    let fixture = calculator("project-semantic-unit");
    let manifest = fixture.join("semaprax.toml");
    let mut snapshot = crate::project::load_snapshot(&manifest).unwrap();
    let app = fixture.join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    let first = snapshot.with_authenticated_request(|snapshot| {
        let rendered = snapshot.semantic_graph().to_owned();
        std::fs::write(&app, format!("{source}\n")).unwrap();
        Ok(rendered)
    });
    assert!(first.is_err());

    let acted = std::cell::Cell::new(false);
    let second = snapshot.with_authenticated_request(|_| {
        acted.set(true);
        Ok(())
    });
    assert!(second.is_err());
    assert!(!acted.get());
}

#[test]
fn retained_project_impact_is_project_bound_reverse_only_and_deterministic() {
    let fixture = calculator("project-semantic-unit");
    let manifest_path = fixture.join("semaprax.toml");
    let render = || {
        let snapshot = crate::project::load_snapshot(&manifest_path).unwrap();
        snapshot
            .semantic
            .impact(
                snapshot.manifest.name(),
                snapshot.project_revision(),
                snapshot.manifest.test_module(),
                WorkspaceAnalysisTargetKind::Declaration,
                "calculator.add",
                WorkspaceImpactOptions::default(),
            )
            .unwrap()
    };
    let first = render();
    assert_eq!(first, render());
    assert!(!first.ends_with('\n'));

    let report: serde_json::Value = serde_json::from_str(&first).unwrap();
    assert_eq!(report["schema"], PROJECT_SEMANTIC_IMPACT_SCHEMA);
    assert_eq!(report["project_schema"], "semaprax.project.v1");
    assert_eq!(report["query"]["direction"], "reverse");
    assert_eq!(report["project_graph_digest"], {
        let snapshot = crate::project::load_snapshot(&manifest_path).unwrap();
        snapshot.semantic.graph_digest().to_owned()
    });
    assert!(report.get("workspace_manifest_schema").is_none());
    assert!(report["affected"].as_array().unwrap().len() > 1);
    assert!(!report["dependency_edges"].as_array().unwrap().is_empty());
    assert_eq!(
        report["budget"]["used_output_bytes"].as_u64().unwrap() as usize,
        first.len()
    );

    let snapshot = crate::project::load_snapshot(&manifest_path).unwrap();
    let truncated = snapshot
        .semantic
        .impact(
            snapshot.manifest.name(),
            snapshot.project_revision(),
            snapshot.manifest.test_module(),
            WorkspaceAnalysisTargetKind::Declaration,
            "calculator.add",
            WorkspaceImpactOptions::new(16, 4096, 1).unwrap(),
        )
        .unwrap();
    let truncated: serde_json::Value = serde_json::from_str(&truncated).unwrap();
    assert_eq!(truncated["truncation"]["truncated"], true);
    assert!(!truncated["frontier"].as_array().unwrap().is_empty());
}

#[test]
fn project_impact_and_context_follow_calls_inside_one_file() {
    let fixture = calculator("project-semantic-unit");
    let core = fixture.join("src/core.spx");
    let source = std::fs::read_to_string(&core).unwrap();
    std::fs::write(
        &core,
        source.replace("    left * right\n", "    scale(left, right)\n")
            + "\n@id(\"calculator.scale\")\nfn scale(left: i64, right: i64) -> i64\n{\n    left * right\n}\n",
    )
    .unwrap();
    let snapshot = crate::project::load_snapshot(&fixture.join("semaprax.toml")).unwrap();
    let kind = WorkspaceAnalysisTargetKind::Declaration;
    let impact: serde_json::Value = serde_json::from_str(
        &snapshot
            .semantic_impact(kind, "calculator.scale", WorkspaceImpactOptions::default())
            .unwrap(),
    )
    .unwrap();
    let depth = |id: &str| {
        impact["affected"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .map(|row| (row["minimum_depth"].as_u64().unwrap(), &row["reasons"]))
    };
    let call = serde_json::json!(["call"]);
    assert_eq!(depth("calculator.multiply"), Some((1, &call)));
    // The caller in another file is reached through the call inside this one.
    assert_eq!(depth("calculator.app.main"), Some((2, &call)));
    let edge = impact["dependency_edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["target"] == "calculator.scale")
        .unwrap();
    assert_eq!(edge["caller"], "calculator.multiply");
    assert_eq!(edge["caller_path"], "src/core.spx");
    assert_eq!(edge["target_path"], "src/core.spx");
    assert_eq!(edge["ast_path"], "body.tail");

    let context: serde_json::Value = serde_json::from_str(
        &snapshot
            .semantic_context(
                kind,
                "calculator.multiply",
                WorkspaceContextOptions::new(
                    WorkspaceAnalysisDirection::Forward,
                    1,
                    1024 * 1024,
                    16,
                )
                .unwrap(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(context["edges"].as_array().unwrap().len(), 1);
    assert_eq!(context["nodes"][1]["id"], "calculator.scale");
}

#[test]
fn a_record_is_the_caller_of_its_invariant_clauses() {
    let fixture = calculator("project-semantic-unit");
    let core = fixture.join("src/core.spx");
    let source = std::fs::read_to_string(&core).unwrap();
    // A record precedes the functions in canonical source.
    let record = r#"module calculator.core;

@id("calculator.seats")
record Seats {
    @id("calculator.seats.count")
    count: i64,
}
    requires low(count)
"#;
    let low = r#"
@id("calculator.low")
fn low(count: i64) -> bool
{
    count < 100
}
"#;
    let source = source.replacen("module calculator.core;\n", record, 1);
    std::fs::write(&core, source + low).unwrap();
    let snapshot = crate::project::load_snapshot(&fixture.join("semaprax.toml")).unwrap();
    let impact: serde_json::Value = serde_json::from_str(
        &snapshot
            .semantic_impact(
                WorkspaceAnalysisTargetKind::Declaration,
                "calculator.low",
                WorkspaceImpactOptions::default(),
            )
            .unwrap(),
    )
    .unwrap();
    let affected = impact["affected"].as_array().unwrap();
    assert!(
        affected
            .iter()
            .any(|row| row["id"] == "calculator.seats" && row["minimum_depth"] == 1),
        "{affected:?}"
    );
    let revision = snapshot.retain_revision();
    assert!(revision
        .checked_calls()
        .contains(&("calculator.seats", "calculator.low")));
}
