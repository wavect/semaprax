use super::super::{
    build_owned, finish_build, partition_law_sources, prepare_workspace_sources, BuiltProject,
};
use super::{ProjectFrontendCache, ProjectFrontendSource, ProjectManifest};
use crate::diagnostic::Diagnostic;
use crate::semantic_workspace::{preflight_owned, SemanticWorkspaceSource};
use crate::workspace_graph::{self, WorkspaceSource};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/std-num-ratio-consumer")
}

fn manifest() -> ProjectManifest {
    ProjectManifest::parse(&std::fs::read_to_string(root().join("semaprax.toml")).unwrap()).unwrap()
}

fn inputs(manifest: &ProjectManifest) -> Vec<SemanticWorkspaceSource> {
    manifest
        .sources()
        .iter()
        .map(|path| {
            SemanticWorkspaceSource::new(
                path.clone(),
                std::fs::read_to_string(root().join(path)).unwrap(),
            )
        })
        .collect()
}

// The unchanged ordinary Workspace route still parses independently on both
// passes. Keep the Project setup and finish identical to build_owned.
fn previous(
    manifest: &ProjectManifest,
    sources: Vec<SemanticWorkspaceSource>,
) -> Result<BuiltProject, Vec<Diagnostic>> {
    let (mut sources, laws, facts) = partition_law_sources(manifest, sources)?;
    let paths = prepare_workspace_sources(manifest, &mut sources)?;
    let preflight = preflight_owned(&paths, sources)?;
    finish_build(manifest, preflight, None, laws, facts, None)
}

fn counted<T>(operation: impl FnOnce() -> T) -> (T, Vec<String>) {
    let before = crate::TEST_PUBLIC_PARSE_CALLS.with(|n| n.get());
    crate::TEST_PUBLIC_PARSE_SITES.with(|sites| assert!(sites.replace(Some(Vec::new())).is_none()));
    let value = operation();
    let sites = crate::TEST_PUBLIC_PARSE_SITES.with(|sites| sites.take().unwrap());
    assert_eq!(
        crate::TEST_PUBLIC_PARSE_CALLS.with(|n| n.get()) - before,
        sites.len()
    );
    (value, sites)
}

fn prelude_calls(sites: &[String]) -> usize {
    sites.iter().filter(|s| s.contains("prelude.rs:")).count()
}

// This fixture's single successful core attempt dominates canonical source
// bytes. The typed reporting bank replaces the ordinary forwarding bank.
// Predict the entire typed artifact from the ordinary one, without taking any
// budget or digest field from the observed typed JSON.
fn reporting_graph(current: &BuiltProject, controls: usize) -> String {
    use sha2::{Digest, Sha256};
    let graph = current.semantic.graph();
    let value: serde_json::Value = serde_json::from_str(graph).unwrap();
    let ordinary =
        usize::try_from(value["budget"]["used_builder_bytes"].as_u64().unwrap()).unwrap();
    let forwarding = workspace_graph::graph_forwarding_controls::<Vec<Diagnostic>>();
    let typed = ordinary
        .checked_sub(forwarding)
        .unwrap()
        .checked_add(controls)
        .unwrap();
    assert!(typed > ordinary);
    let digest = |payload: &str| {
        let mut hash = Sha256::new();
        hash.update(b"semaprax.project-semantic-graph.artifact-digest.v1\0");
        hash.update((payload.len() as u64).to_le_bytes());
        hash.update(payload.as_bytes());
        format!("sha256:{:x}", crate::digest_hex::LowerHex(hash.finalize()))
    };
    let old_field = format!(r#","graph_digest":"{}""#, current.semantic.graph_digest());
    let (prefix, rest) = graph.split_once(&old_field).unwrap();
    assert_eq!(
        digest(&format!("{prefix}{rest}")),
        current.semantic.graph_digest()
    );
    let (before, after) = rest
        .split_once(&format!(r#""used_builder_bytes":{ordinary},"#))
        .unwrap();
    let suffix = format!(r#"{before}"used_builder_bytes":{typed},{after}"#);
    let new_digest = digest(&format!("{prefix}{suffix}"));
    eprintln!("OPT3399 ordinary={ordinary} forwarding={forwarding} reporting_controls={controls} typed={typed}");
    format!(r#"{prefix},"graph_digest":"{new_digest}"{suffix}"#)
}

#[test]
fn ordinary_project_revision_reuses_construction_only_and_preserves_replay() {
    let manifest = manifest();
    let (old, before) = counted(|| previous(&manifest, inputs(&manifest)).unwrap());
    let mut reversed = inputs(&manifest);
    reversed.reverse();
    let (current, after) = counted(|| build_owned(&manifest, reversed).unwrap());
    let n = current.sources.len();
    assert!(n > manifest.sources().len());
    assert_eq!(prelude_calls(&before), 2 * n, "{before:?}");
    assert_eq!(prelude_calls(&after), n, "{after:?}");
    assert_eq!(before.len() - after.len(), n);
    assert_eq!(current.sources, old.sources);
    assert_eq!(current.workspace_manifest, old.workspace_manifest);
    assert_eq!(current.workspace_revision, old.workspace_revision);
    assert_eq!(current.project_revision, old.project_revision);
    assert_eq!(current.semantic.graph(), old.semantic.graph());
    drop(old);

    let reporting = |previous| {
        let mut graph = String::new();
        let (controls, sites) = counted(|| {
            crate::semantic_workspace::reporting::revision_control::measure(previous, || {
                crate::project::with_authenticated_project_reporting(
                    &root().join("semaprax.toml"),
                    |snapshot| {
                        assert_eq!(snapshot.sources(), current.sources.as_slice());
                        assert_eq!(snapshot.workspace_manifest(), current.workspace_manifest);
                        assert_eq!(snapshot.workspace_revision(), current.workspace_revision);
                        assert_eq!(snapshot.project_revision(), current.project_revision);
                        graph.push_str(snapshot.semantic_graph());
                        Ok(())
                    },
                    |diagnostics| diagnostics,
                )
                .unwrap();
            })
        });
        (graph, controls, sites)
    };
    let (old_graph, old_controls, old_typed) = reporting(true);
    let (new_graph, new_controls, typed) = reporting(false);
    assert_eq!(prelude_calls(&old_typed), 2 * n, "{old_typed:?}");
    assert_eq!(prelude_calls(&typed), n, "{typed:?}");
    assert_eq!(old_typed.len() - typed.len(), n);
    assert_eq!(old_controls, new_controls);
    assert_eq!(old_graph, new_graph);
    assert_eq!(new_graph, reporting_graph(&current, new_controls));
    eprintln!("OPT3399 files={n} public_parse_sites before={before:?} after={after:?} reporting_before={old_typed:?} reporting={typed:?}");

    let frontend = inputs(&manifest)
        .into_iter()
        .map(|s| ProjectFrontendSource::new(&s.path, &s.source).unwrap())
        .collect::<Vec<_>>();
    let mut cache = ProjectFrontendCache::new();
    for _ in 0..2 {
        let (built, cached) = counted(|| cache.build(&manifest, &frontend).unwrap());
        assert_eq!(prelude_calls(&cached), 0, "{cached:?}");
        assert_eq!(built.revision().sources(), current.sources.as_slice());
        assert_eq!(
            built.revision().project_revision(),
            current.project_revision
        );
        assert_eq!(built.revision().semantic_graph(), current.semantic.graph());
    }
}

#[test]
fn ordinary_project_revision_requires_same_restored_owner_slot_path_and_bytes() {
    let manifest = manifest();
    let mut sources = inputs(&manifest);
    prepare_workspace_sources(&manifest, &mut sources).unwrap();
    let (mut graph, facts) = workspace_graph::build_owned_retaining_sources(
        sources
            .into_iter()
            .map(|s| WorkspaceSource {
                path: s.path,
                source: s.source,
            })
            .collect(),
    )
    .unwrap();
    for (slot, fact) in facts.iter().enumerate() {
        let path = fact.path.as_str();
        let text = fact.source.as_str();
        let program = graph
            .original_project_program(slot, fact, path, text)
            .unwrap();
        assert_eq!(program, &crate::parse(text, path).unwrap());
        assert_eq!(
            crate::prelude::select(program).contract(),
            crate::prelude::select_source(text).contract()
        );
        assert_eq!(
            crate::graph::revision_from_canonical_program(text, program),
            crate::graph::revision_from_canonical_source(text)
        );
        let copy = workspace_graph::current_source::SourceMetadata::new(
            WorkspaceSource {
                path: path.to_owned(),
                source: text.to_owned(),
            },
            &mut |_| Ok::<_, ()>(()),
        )
        .unwrap();
        assert!(graph
            .original_project_program(slot, &copy, path, text)
            .is_none());
        assert!(graph
            .original_project_program(slot, fact, "stale.spx", text)
            .is_none());
        assert!(graph
            .original_project_program(slot, fact, path, &text[1..])
            .is_none());
        assert!(graph
            .original_project_program((slot + 1) % facts.len(), fact, path, text)
            .is_none());
    }
    let owners = graph.take_current_sources().unwrap();
    let dep = owners
        .iter()
        .find(|owner| owner.input().path.starts_with("dependencies/std.num/"))
        .unwrap();
    assert!(dep.original_ordinals().unwrap().len() < dep.program().functions.len());
    let first = &facts[0];
    assert!(graph
        .original_project_program(0, first, &first.path, &first.source)
        .is_none());
}

#[test]
fn ordinary_project_revision_preserves_changed_source_refusals() {
    let manifest = manifest();
    for broken in ["", "module invalid; this is not source"] {
        let changed = || {
            let mut sources = inputs(&manifest);
            sources[1].source = broken.to_owned();
            sources
        };
        let report = |result: Result<BuiltProject, Vec<Diagnostic>>| {
            result
                .err()
                .expect("bad source")
                .iter()
                .map(Diagnostic::json)
                .collect::<Vec<_>>()
        };
        let old = report(previous(&manifest, changed()));
        assert!(!old.is_empty());
        assert_eq!(report(build_owned(&manifest, changed())), old);
    }
}
