use super::super::{
    build_owned, render_project_semantic_graph, render_semantic_graph, AuthenticatedSourceFact,
    AuthenticatedWorkspaceGraphBuild, AuthenticatedWorkspaceStorageUsage, WorkspaceSource,
};
use super::*;
use crate::workspace_analysis::{WorkspaceAnalysis, WorkspaceAnalysisTarget};
use serde_json::{json, Value};

const PROVIDER: &str = "module generic.provider;\n\n\
@id(\"generic.pick\") fn pick<T>(left: T, right: T) -> T { left }\n\
@id(\"generic.pair\") record Pair<T> { @id(\"generic.pair.value\") value: T, }\n\
@id(\"generic.plain\") fn plain() -> i64 { 1 }\n\
@id(\"generic.size\") fn size(text: borrow str) -> i64 { str_len_bytes(text) }\n\
@id(\"generic.name\") fn name() -> string { \"a\" }\n\
@id(\"generic.maybe\") fn maybe(value: Option<i64>) -> Option<i64> { value }\n";
const PLAIN: &str = "module generic.entry;\n\
use function @id(\"generic.plain\") from generic.provider as plain;\n\n\
@id(\"generic.main\") fn main() -> i64 { plain() }\n";
const FUNCTION: &str = "module generic.entry;\n\
use function @id(\"generic.pick\") from generic.provider as pick;\n\n\
@id(\"generic.main\") fn main() -> i64 { pick<i64>(1, 2) }\n";
const TYPE: &str = "module generic.entry;\n\
use type @id(\"generic.pair\") from generic.provider as Pair;\n\n\
@id(\"generic.main\") fn main() -> i64 { Pair<i64> { value: 1 }.value }\n";
const BORROWED: &str = "module generic.entry;\n\
use function @id(\"generic.size\") from generic.provider as size;\n\n\
@id(\"generic.main\") fn main() -> i64 { let text = \"a\"; size(string_as_str(text)) }\n";
const OWNED: &str = "module generic.entry;\n\
use function @id(\"generic.name\") from generic.provider as name;\n\n\
@id(\"generic.main\") fn main() -> i64 { let text = name(); 0 }\n";
const UNREACHED: &str = "module generic.reverse;\n\
use function @id(\"generic.pick\") from generic.provider as pick;\n\n\
@id(\"generic.reverse\") fn reverse() -> i64 { pick<i64>(1, 2) }\n";

fn projection(entry: &str) -> WorkspaceGraphProjection {
    let sources = [
        ("a/provider.spx", PROVIDER),
        ("b/entry.spx", entry),
        ("c/reverse.spx", UNREACHED),
    ]
    .map(|(path, text)| {
        let program = crate::parse(text, std::path::Path::new(path)).expect("fixture parses");
        WorkspaceSource {
            path: path.to_owned(),
            source: crate::format::canonical(&program),
        }
    });
    let facts = sources
        .iter()
        .map(|source| {
            let fact = AuthenticatedSourceFact {
                path: source.path.clone(),
                source_graph_schema: "semaprax.semantic-graph.v14".to_owned(),
                source_revision: format!("revision:{}", source.path),
                source_digest: format!("sha256:{:064x}", source.source.len()),
            };
            (source.path.clone(), fact)
        })
        .collect();
    AuthenticatedWorkspaceGraphBuild {
        workspace_revision: "sha256:workspace".to_owned(),
        sources: facts,
        storage: AuthenticatedWorkspaceStorageUsage {
            manifest_bytes: 1,
            retained_generations: 1,
            staging_attempts: 1,
            unexpected_inventory_entries: 0,
        },
        graph: build_owned(sources.into()).expect("fixture workspace must validate"),
    }
    .project("generic.entry")
    .expect("fixture projects")
}

fn workspace(entry: &str) -> Value {
    let graph = render_semantic_graph(projection(entry)).expect("graph renders");
    let wire: Value = serde_json::from_str(graph.to_json()).unwrap();
    assert_eq!(wire["schema"], graph.schema());
    assert_eq!(wire["nonclaims"], json!(graph.nonclaims()));
    wire
}

fn project(entry: &str) -> Value {
    let graph = render_project_semantic_graph(
        &projection(entry),
        "semaprax.project.v1",
        "generic",
        "sha256:project",
        "generic.entry",
        &[],
    )
    .expect("Project graph renders");
    serde_json::from_str(&graph.into_parts().0).unwrap()
}

fn context(entry: &str) -> Value {
    let analysis = WorkspaceAnalysis::build(projection(entry)).unwrap();
    let target = WorkspaceAnalysisTarget::declaration("generic.main").unwrap();
    let review = analysis.render_review(target).unwrap();
    serde_json::from_str(&review.json).unwrap()
}

#[test]
fn a_graph_without_import_facts_keeps_v1_and_its_nonclaims() {
    // `c/reverse.spx` has a generic import, outside the closure of the entry.
    let graph = workspace(PLAIN);
    assert_eq!(graph["schema"], super::super::WORKSPACE_GRAPH_SCHEMA);
    assert_eq!(graph["nonclaims"], json!(super::super::NONCLAIMS));
    assert_eq!(
        super::super::NONCLAIMS[6],
        "no_generic_cross_file_composition"
    );
    assert!(graph.get("import_facts").is_none());
    let review = context(PLAIN);
    assert_eq!(review["schema"], "semaprax.workspace-semantic-review.v1");
    assert_eq!(review["nonclaims"][4], "no_generic_cross_file_composition");
    assert_eq!(
        review["nonclaims"][6],
        "no_cross_file_resource_interface_ownership_borrowing_or_lifetime_composition"
    );
    // A Copy outcome of the compiler has no owner.
    let optional = PLAIN
        .replace("generic.plain", "generic.maybe")
        .replace("plain", "maybe")
        .replace("maybe() }", "match maybe(Option<i64>::None {}) { Option::Some { value } => value, Option::None {} => 0, } }");
    assert_eq!(
        workspace(&optional)["schema"],
        super::super::WORKSPACE_GRAPH_SCHEMA
    );
}

#[test]
fn an_import_against_a_nonclaim_selects_a_schema_that_states_what_stays_excluded() {
    let excluded = [&GENERIC[..], &OWNERSHIP[..]].concat();
    for (entry, generic, ownership) in [
        (FUNCTION, json!(["generic.pick"]), json!([])),
        (TYPE, json!(["generic.pair"]), json!([])),
        (BORROWED, json!([]), json!(["generic.size"])),
        (OWNED, json!([]), json!(["generic.name"])),
    ] {
        let graph = workspace(entry);
        assert_eq!(graph["schema"], SCHEMA);
        assert_eq!(
            graph["import_facts"],
            json!({
                "base_schema": super::super::WORKSPACE_GRAPH_SCHEMA,
                "authority": "none",
                "generic": generic,
                "ownership": ownership
            })
        );
        let nonclaims = graph["nonclaims"].as_array().unwrap();
        assert_eq!(nonclaims[..6], super::super::NONCLAIMS[..6]);
        assert_eq!(nonclaims[6..13], excluded[..]);
        assert_eq!(nonclaims[13..], super::super::NONCLAIMS[8..]);

        let review = context(entry);
        assert_eq!(review["schema"], "semaprax.workspace-semantic-review.v2");
        for (artifact, schema) in [
            (&review["context"], "semaprax.workspace-semantic-context.v2"),
            (&review["impact"], "semaprax.workspace-semantic-impact.v2"),
        ] {
            assert_eq!(artifact["schema"], schema);
            let nonclaims = artifact["nonclaims"].as_array().unwrap();
            assert_eq!(nonclaims[4..8], GENERIC[..]);
            assert_eq!(
                nonclaims[8],
                "automatic_target_identity_is_revision_scoped_not_persistent_patch_address"
            );
            assert_eq!(nonclaims[9..12], OWNERSHIP[..]);
        }
    }
}

#[test]
fn a_project_graph_does_the_same() {
    assert_eq!(project(PLAIN)["schema"], super::super::PROJECT_GRAPH_SCHEMA);
    for entry in [FUNCTION, BORROWED] {
        let graph = project(entry);
        assert_eq!(graph["schema"], PROJECT_SCHEMA);
        assert_eq!(
            graph["import_facts"]["base_schema"],
            super::super::PROJECT_GRAPH_SCHEMA
        );
        let nonclaims = graph["nonclaims"].as_array().unwrap();
        assert_eq!(nonclaims[4..8], GENERIC[..]);
        assert_eq!(nonclaims[8..11], OWNERSHIP[..]);
        assert!(!nonclaims.contains(&json!(super::super::PROJECT_GRAPH_NONCLAIMS[4])));
    }
}

#[test]
fn a_change_reference_finds_the_import_that_the_graph_has() {
    let finds = |entry: &str| {
        let declared = Declared {
            generic: BTreeSet::from(["generic.pick".to_owned()]),
            ownership: BTreeSet::from(["generic.size".to_owned()]),
        };
        reached(&declared, projection(entry).edges(), "b/entry.spx")
    };
    assert!(finds(FUNCTION) && finds(BORROWED));
    assert!(!finds(PLAIN));
}
