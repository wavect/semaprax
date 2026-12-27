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
    finish_build(manifest, preflight, None, laws, facts)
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

    let (_, typed) = counted(|| {
        crate::project::with_authenticated_project_reporting(
            &root().join("semaprax.toml"),
            |snapshot| {
                assert_eq!(snapshot.sources(), current.sources.as_slice());
                assert_eq!(snapshot.workspace_manifest(), current.workspace_manifest);
                assert_eq!(snapshot.project_revision(), current.project_revision);
                assert_eq!(snapshot.semantic_graph(), current.semantic.graph());
                Ok(())
            },
            |diagnostics| diagnostics,
        )
        .unwrap()
    });
    assert_eq!(prelude_calls(&typed), n, "{typed:?}");
    eprintln!("OPT3399 files={n} public_parse_sites before={before:?} after={after:?} reporting={typed:?}");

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
