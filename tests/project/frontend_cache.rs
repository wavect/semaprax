use crate::cache_fixture::{errors, image, same, Fixture};
use semaprax::project::{
    ImageWorkspace, ProjectFrontendBuild, ProjectFrontendCache, ProjectFrontendSource,
    ProjectManifest,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn work(build: &ProjectFrontendBuild, parsed: usize, reused: usize) -> Value {
    let report: Value = serde_json::from_str(build.to_json()).unwrap();
    assert_eq!(report["work"]["modules_parsed"], parsed);
    assert_eq!(report["work"]["canonicalizer_calls"], parsed);
    assert_eq!(report["work"]["modules_reused"], reused);
    assert_eq!(report["work"]["cached_AST_clones"], reused);
    assert_eq!(report["work"]["modules_resolved"], 4);
    assert_eq!(report["work"]["checked_HIR_reused"], 0);
    assert_eq!(report["work"]["full_link_and_profile_admission"], true);
    report
}
#[test]
fn warm_sources_skip_actual_parsing_and_formatting_without_changing_cold_bytes() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest();
    let mut cache = ProjectFrontendCache::new();
    let cold = cache.build(&manifest, &fixture.sources()).unwrap();
    work(&cold, 4, 0);
    same(cold.revision(), fixture.cold().unwrap());
    let warm = cache.build(&manifest, &fixture.sources()).unwrap();
    let report = work(&warm, 0, 4);
    assert_eq!(report["invalidated_sources"], json!([]));
    assert_eq!(report["manifest_context_reset"], false);
    same(warm.revision(), fixture.cold().unwrap());
    let repeated = cache.build(&manifest, &fixture.sources()).unwrap();
    assert_eq!(warm.to_json(), repeated.to_json());
}

#[test]
fn leaf_and_provider_edits_each_invalidate_exactly_their_own_unchanged_ast_text() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest();
    let mut cache = ProjectFrontendCache::new();
    cache.build(&manifest, &fixture.sources()).unwrap();
    fixture.replace("src/app.spx", "multiply(6, 7)", "multiply(6, 8)");
    let leaf = cache.build(&manifest, &fixture.sources()).unwrap();
    let report = work(&leaf, 1, 3);
    assert_eq!(report["invalidated_sources"], json!(["src/app.spx"]));
    same(leaf.revision(), fixture.cold().unwrap());
    // #130/#131: a provider's own body edit invalidates only the provider's
    // AST-cache entry. `src/app.spx` and `src/tests.spx` import `add` from
    // `src/core.spx` but their own source bytes are untouched, so their
    // cached `Program` is bit-identical to a fresh reparse (parsing is a
    // pure function of a file's own text) and is reused here instead of
    // being reparsed. This is still fully checked: `same` below compares the
    // complete admitted revision and semantic graph against an independent
    // cold build on the exact same edited sources, so a reused AST that
    // somehow disagreed with the provider's new signature would fail this
    // assertion, not silently pass.
    fixture.replace("src/core.spx", "left + right", "left + right + 1");
    let provider = cache.build(&manifest, &fixture.sources()).unwrap();
    let report = work(&provider, 1, 3);
    assert_eq!(report["invalidated_sources"], json!(["src/core.spx"]));
    same(provider.revision(), fixture.cold().unwrap());
}

#[test]
fn changed_import_signature_is_rechecked_and_failed_build_does_not_poison_cache() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest();
    let mut cache = ProjectFrontendCache::new();
    cache.build(&manifest, &fixture.sources()).unwrap();
    let original = fixture.read("src/core.spx");
    fixture.replace(
        "src/core.spx",
        "fn add(left: i64, right: i64)",
        "fn add(left: i64, right: i64, extra: i64)",
    );
    let warm_errors = errors(cache.build(&manifest, &fixture.sources()));
    let cold_errors = errors(fixture.cold());
    assert_eq!(format!("{warm_errors:?}"), format!("{cold_errors:?}"));
    std::fs::write(fixture.0.path().join("src/core.spx"), original).unwrap();
    work(&cache.build(&manifest, &fixture.sources()).unwrap(), 0, 4);
    let mut noncanonical = fixture.sources();
    noncanonical[0] = ProjectFrontendSource::new(
        noncanonical[0].path(),
        &format!("{}\n", noncanonical[0].source()),
    )
    .unwrap();
    assert!(errors(cache.build(&manifest, &noncanonical))
        .iter()
        .any(|d| d.code == "SPX-G170"));
    work(&cache.build(&manifest, &fixture.sources()).unwrap(), 0, 4);
}

#[test]
fn exact_manifest_context_resets_every_module_and_duplicate_paths_reject() {
    let fixture = Fixture::new();
    let mut cache = ProjectFrontendCache::new();
    let manifest = fixture.manifest();
    cache.build(&manifest, &fixture.sources()).unwrap();
    let changed = ProjectManifest::parse(
        &manifest
            .to_canonical_toml()
            .replace("name = \"calculator\"", "name = \"calculator-new\""),
    )
    .unwrap();
    let build = cache.build(&changed, &fixture.sources()).unwrap();
    assert_eq!(work(&build, 4, 0)["manifest_context_reset"], true);
    let mut duplicate = fixture.sources();
    duplicate.push(ProjectFrontendSource::new(duplicate[0].path(), duplicate[0].source()).unwrap());
    assert!(errors(cache.build(&changed, &duplicate))
        .iter()
        .any(|d| d.code == "SPX-G255"));
    work(&cache.build(&changed, &fixture.sources()).unwrap(), 0, 4);
}

#[test]
fn image_refresh_admits_owned_changes_without_a_prebuilt_changed_revision() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest();
    let original = image(fixture.cold().unwrap());
    let expected = original.image_digest().to_owned();
    let mut workspace = ImageWorkspace::with_frontend_cache(Arc::clone(&original)).unwrap();
    let repeated = workspace
        .refresh_owned_sources(&manifest, &fixture.sources(), &expected)
        .unwrap();
    assert!(repeated.image_reused());
    assert!(Arc::ptr_eq(workspace.image(), &original));
    let report: Value = serde_json::from_str(repeated.to_json()).unwrap();
    assert_eq!(report["frontend_work"]["work"]["modules_parsed"], 0);
    assert_eq!(report["frontend_work"]["work"]["modules_resolved"], 4);
    fixture.replace("src/app.spx", "multiply(6, 7)", "multiply(6, 8)");
    // No changed ProjectRevision has been built before this call.
    let changed = workspace
        .refresh_owned_sources(&manifest, &fixture.sources(), &expected)
        .unwrap();
    let report: Value = serde_json::from_str(changed.to_json()).unwrap();
    assert_eq!(report["frontend_work"]["work"]["modules_parsed"], 1);
    assert_eq!(report["frontend_work"]["work"]["modules_reused"], 3);
    assert!(!changed.image_reused());
    same(workspace.image().revision(), fixture.cold().unwrap());
    let retained = Arc::clone(workspace.image());
    assert!(
        errors(workspace.refresh_owned_sources(&manifest, &fixture.sources(), &expected))
            .iter()
            .any(|d| d.code == "SPX-G251")
    );
    assert!(Arc::ptr_eq(workspace.image(), &retained));
    let expected = retained.image_digest().to_owned();
    let mut invalid = fixture.sources();
    invalid[0] = ProjectFrontendSource::new("src/app.spx", "invalid").unwrap();
    assert!(workspace
        .refresh_owned_sources(&manifest, &invalid, &expected)
        .is_err());
    assert!(Arc::ptr_eq(workspace.image(), &retained));
    let report = workspace
        .refresh_owned_sources(&manifest, &fixture.sources(), &expected)
        .unwrap();
    let report: Value = serde_json::from_str(report.to_json()).unwrap();
    assert_eq!(report["frontend_work"]["work"]["modules_reused"], 4);
    let mut legacy = ImageWorkspace::new(retained);
    assert!(
        errors(legacy.refresh_owned_sources(&manifest, &fixture.sources(), &expected))
            .iter()
            .any(|d| d.code == "SPX-G255")
    );
}
