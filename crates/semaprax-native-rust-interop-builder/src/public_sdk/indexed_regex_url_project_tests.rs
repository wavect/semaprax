use super::*;
use crate::indexed_binding::SelectedPackage;
use semaprax_rust_api_index::RustApiIndex;
use std::fs;

const SOURCE: &str = include_str!("../../../../examples/ri13-m1-regex-url/project/src/app.spx");
const TESTS: &str = include_str!("../../../../examples/ri13-m1-regex-url/project/src/tests.spx");
const MANIFEST: &str = include_str!("../../../../examples/ri13-m1-regex-url/project/semaprax.toml");
const REGEX_INDEX: &[u8] =
    include_bytes!("../../../semaprax-rust-api-index/fixtures/regex-1.13.1-index-envelope.json");
const URL_INDEX: &[u8] =
    include_bytes!("../../../semaprax-rust-api-index/fixtures/url-2.5.8-index-envelope.json");
const REGEX_LOCK: &[u8] =
    include_bytes!("../../../semaprax-toolchain/src/fixtures/ri06-regex-1.13.1.Cargo.lock");
const URL_LOCK: &[u8] =
    include_bytes!("../../../semaprax-toolchain/src/fixtures/ri06-url-2.5.8.Cargo.lock");
const RI13_SOURCE: &str =
    include_str!("../../../../examples/ri13-combined-app/unified-project/src/app.spx");
const RI13_TESTS: &str =
    include_str!("../../../../examples/ri13-combined-app/unified-project/src/tests.spx");
const RI13_MANIFEST: &str =
    include_str!("../../../../examples/ri13-combined-app/unified-project/semaprax.toml");

use crate::test_temp_dir::TempDir;

#[test]
fn one_held_regex_url_project_authenticates_four_imports_two_exports_and_both_locks() {
    // The checked-in registry envelopes are pinned to macOS arm64.
    if target_triple() != Some("aarch64-apple-darwin") {
        return;
    }
    let parsed = semaprax::parse(SOURCE, Path::new("src/app.spx")).unwrap();
    assert_eq!(semaprax::format::canonical(&parsed), SOURCE);
    let parsed_tests = semaprax::parse(TESTS, Path::new("src/tests.spx")).unwrap();
    assert_eq!(semaprax::format::canonical(&parsed_tests), TESTS);
    let root = TempDir::new_canonical("ri13-m1");
    fs::create_dir_all(root.path().join("src")).unwrap();
    fs::write(root.path().join("src/app.spx"), SOURCE).unwrap();
    fs::write(root.path().join("src/tests.spx"), TESTS).unwrap();
    fs::write(root.path().join("semaprax.toml"), MANIFEST).unwrap();
    let regex_index = RustApiIndex::admit_extractor_output(REGEX_INDEX).unwrap();
    let regex_json = regex_index.canonical_json();
    let url_index = RustApiIndex::admit_extractor_output(URL_INDEX).unwrap();
    let url_json = url_index.canonical_json();
    let regex_package = SelectedPackage {
        cargo_alias: "regex_alias",
        name: "regex",
        version: "1.13.1",
        source_sha256: regex_index.package().source_sha256.as_str(),
        target: regex_index.target(),
        feature_digest: regex_index.feature_digest(),
        stable_rustc_version: regex_index.stable_rustc_version(),
    };
    let url_package = SelectedPackage {
        cargo_alias: "url_alias",
        name: "url",
        version: "2.5.8",
        source_sha256: url_index.package().source_sha256.as_str(),
        target: url_index.target(),
        feature_digest: url_index.feature_digest(),
        stable_rustc_version: url_index.stable_rustc_version(),
    };
    let regex =
        ["regex.new", "regex.match"].map(|import_id| IndexedProjectRegexRegistrySelection {
            source_path: "src/app.spx",
            source: SOURCE,
            import_id,
            index_bytes: regex_json.as_bytes(),
            package: regex_package,
        });
    let url = ["url.new", "url.view"].map(|import_id| IndexedProjectUrlRegistrySelection {
        source_path: "src/app.spx",
        source: SOURCE,
        import_id,
        index_bytes: url_json.as_bytes(),
        package: url_package,
    });
    let manifest_path = root.path().join("semaprax.toml");
    let built = prepare_indexed_regex_url_project_packages(
        &manifest_path,
        &regex,
        &url,
        "regex.run",
        "url.run",
        REGEX_LOCK,
        URL_LOCK,
    )
    .unwrap();
    assert_eq!(built.regex.project_subject_digest(), built.subject_digest);
    assert_eq!(built.url.project_subject_digest(), built.subject_digest);
    assert_eq!(built.regex.cargo_lock(), REGEX_LOCK);
    assert_eq!(built.url.cargo_lock(), URL_LOCK);
    let regex_lib = std::str::from_utf8(built.regex.lib_rs()).unwrap();
    let url_lib = std::str::from_utf8(built.url.lib_rs()).unwrap();
    assert!(regex_lib.contains("pub fn run()"));
    assert!(url_lib.contains("pub fn run()"));
    for lib in [regex_lib, url_lib] {
        assert!(lib.contains("pub const MAX_BATCH_OPERATIONS:usize=4096;"));
        assert!(lib.contains("pub fn run_batch(operations:usize)->Result<BatchMetrics,i32>"));
        assert!(lib.contains("adapter_copy_events"));
        assert!(lib.contains("borrowed_input_bytes"));
        assert!(lib.contains("fn run_in_context(context:u64)->Result<i64,i32>"));
        assert!(lib.contains("run_in_context(context)"));
        assert!(!lib.contains("checksum=checksum.checked_add(run()?)"));
    }
    assert!(std::str::from_utf8(built.regex.descriptor())
        .unwrap()
        .contains("\"batch_api\":\"checked-export-repeat.v1\""));
    assert!(std::str::from_utf8(built.url.descriptor())
        .unwrap()
        .contains("\"batch_api\":\"checked-export-repeat.v1\""));
    assert_ne!(built.regex.c_source(), built.url.c_source());
    assert!(regex_lib
        .contains("let context=spx_result_owner_context_new(); if context==0{return Err(4)}"));
    assert!(url_lib
        .contains("let context=spx_url_result_owner_context_new(); if context==0{return Err(4)}"));
    assert!(regex_lib.contains("if !projected_borrow_matches_target(){let _=spx_result_owner_context_close(context);return Err(5)}"));
    assert!(url_lib.contains("if !projected_borrow_matches_target(){let _=spx_url_result_owner_context_close(context);return Err(5)}"));
    assert!(std::str::from_utf8(built.url.lib_rs())
        .unwrap()
        .contains("spx_url_result_owner_context_new"));
    assert!(!std::str::from_utf8(built.url.lib_rs())
        .unwrap()
        .contains("spx_result_owner_context_new"));
    assert!(std::str::from_utf8(built.url.c_source())
        .unwrap()
        .contains("spx_url_result_owner_new_utf8"));
    let wrong_lock = prepare_indexed_regex_url_project_packages(
        &manifest_path,
        &regex,
        &url,
        "regex.run",
        "url.run",
        URL_LOCK,
        URL_LOCK,
    )
    .unwrap_err();
    assert!(wrong_lock[0].message.contains("pinned lock"));
    let wrong_export = prepare_indexed_regex_url_project_packages(
        &manifest_path,
        &regex,
        &url,
        "url.run",
        "regex.run",
        REGEX_LOCK,
        URL_LOCK,
    )
    .unwrap_err();
    assert!(
        wrong_export[0].message.contains("Regex Project")
            || wrong_export[0].message.contains("Url Project")
    );
    let stale_source = SOURCE.replace("example.invalid", "other.invalid");
    assert_ne!(SOURCE, stale_source);
    fs::write(root.path().join("src/app.spx"), stale_source).unwrap();
    let stale = prepare_indexed_regex_url_project_packages(
        &manifest_path,
        &regex,
        &url,
        "regex.run",
        "url.run",
        REGEX_LOCK,
        URL_LOCK,
    )
    .unwrap_err();
    assert_eq!(stale[0].code, "SPX-B142");
}

#[test]
fn closed_ri13_profile_binds_indexed_m1_signatures_before_future_admission() {
    // The checked-in registry envelopes are pinned to macOS arm64.
    if target_triple() != Some("aarch64-apple-darwin") {
        return;
    }
    let root = TempDir::new_canonical("ri13-indexed-future");
    fs::create_dir_all(root.path().join("src")).unwrap();
    let source = semaprax::format::canonical(
        &semaprax::parse(RI13_SOURCE, Path::new("src/app.spx")).unwrap(),
    );
    let tests = semaprax::format::canonical(
        &semaprax::parse(RI13_TESTS, Path::new("src/tests.spx")).unwrap(),
    );
    fs::write(root.path().join("src/app.spx"), &source).unwrap();
    fs::write(root.path().join("src/tests.spx"), tests).unwrap();
    let manifest_path = root.path().join("semaprax.toml");
    fs::write(&manifest_path, RI13_MANIFEST).unwrap();

    let regex_index = RustApiIndex::admit_extractor_output(REGEX_INDEX).unwrap();
    let regex_json = regex_index.canonical_json();
    let url_index = RustApiIndex::admit_extractor_output(URL_INDEX).unwrap();
    let url_json = url_index.canonical_json();
    let regex_package = SelectedPackage {
        cargo_alias: "regex_alias",
        name: "regex",
        version: "1.13.1",
        source_sha256: regex_index.package().source_sha256.as_str(),
        target: regex_index.target(),
        feature_digest: regex_index.feature_digest(),
        stable_rustc_version: regex_index.stable_rustc_version(),
    };
    let url_package = SelectedPackage {
        cargo_alias: "url_alias",
        name: "url",
        version: "2.5.8",
        source_sha256: url_index.package().source_sha256.as_str(),
        target: url_index.target(),
        feature_digest: url_index.feature_digest(),
        stable_rustc_version: url_index.stable_rustc_version(),
    };
    let regex =
        ["regex.new", "regex.match"].map(|import_id| IndexedProjectRegexRegistrySelection {
            source_path: "src/app.spx",
            source: &source,
            import_id,
            index_bytes: regex_json.as_bytes(),
            package: regex_package,
        });
    let url = ["url.new", "url.view"].map(|import_id| IndexedProjectUrlRegistrySelection {
        source_path: "src/app.spx",
        source: &source,
        import_id,
        index_bytes: url_json.as_bytes(),
        package: url_package,
    });

    with_authenticated_indexed_regex_url_project(&manifest_path, &regex, &url, |snapshot| {
        snapshot.check()?;
        assert_eq!(
            snapshot.retain_revision().manifest().project_profile(),
            semaprax::project::ProjectProfile::SourceLocalFutureIndexedRustV1
        );
        assert_eq!(
            snapshot.source_local_future_signature()?.function_id(),
            "ri13.m3.score"
        );
        let graph: serde_json::Value = serde_json::from_str(snapshot.semantic_graph()).unwrap();
        let selected = graph["indexed_rust_imports"]["imports"]
            .as_array()
            .unwrap()
            .iter()
            .map(|import| {
                assert!(import["selected_index_digest"].is_string());
                import["id"].as_str().unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            selected,
            ["regex.match", "regex.new", "url.new", "url.view"]
        );
        let graph_schema = graph["schema"].as_str().unwrap();
        assert_eq!(graph_schema, "semaprax.project-semantic-graph.v7");
        let revision = snapshot.retain_revision();
        snapshot.with_authenticated_native_rust_sdk_subject(|input| {
            let subject = project::ProjectSdkSubject::from_authenticated(&input)?;
            assert_eq!(subject.project_schema, "semaprax.project.v22");
            assert_eq!(subject.graph_schema, graph_schema);
            let wire: serde_json::Value = serde_json::from_str(&subject.canonical).unwrap();
            assert_eq!(wire["schema"], "semaprax.project-native-rust-subject.v2");
            assert_eq!(wire["project_schema"], "semaprax.project.v22");
            assert_eq!(wire["project_graph"]["schema"], graph_schema);
            assert_eq!(
                wire["project_graph"]["digest"],
                revision.semantic_graph_digest()
            );
            project::verify_project_subject(subject.canonical.as_bytes(), &subject).unwrap();
            Ok(())
        })
    })
    .unwrap();

    let packages = prepare_indexed_regex_url_project_packages(
        &manifest_path,
        &regex,
        &url,
        "regex.run",
        "url.run",
        REGEX_LOCK,
        URL_LOCK,
    )
    .unwrap();
    assert_eq!(
        packages.regex.project_subject_digest(),
        packages.subject_digest
    );
    assert_eq!(
        packages.url.project_subject_digest(),
        packages.subject_digest
    );

    let source_drift = source.replace("example.invalid", "other.invalid");
    fs::write(root.path().join("src/app.spx"), source_drift).unwrap();
    let refusal =
        with_authenticated_indexed_regex_url_project(&manifest_path, &regex, &url, |_| Ok(()))
            .unwrap_err();
    assert_eq!(refusal[0].code, "SPX-B142");

    fs::write(root.path().join("src/app.spx"), &source).unwrap();
    let unselected = source.replace(
        "import rust selected fn regex_new",
        "import rust fn regex_new",
    );
    assert_ne!(unselected, source);
    assert_eq!(
        semaprax::check(&unselected, Path::new("src/app.spx")).unwrap_err()[0].code,
        "SPX-P106"
    );
    fs::write(root.path().join("src/app.spx"), &unselected).unwrap();
    let unselected_regex =
        ["regex.new", "regex.match"].map(|import_id| IndexedProjectRegexRegistrySelection {
            source_path: "src/app.spx",
            source: &unselected,
            import_id,
            index_bytes: regex_json.as_bytes(),
            package: regex_package,
        });
    let unselected_url =
        ["url.new", "url.view"].map(|import_id| IndexedProjectUrlRegistrySelection {
            source_path: "src/app.spx",
            source: &unselected,
            import_id,
            index_bytes: url_json.as_bytes(),
            package: url_package,
        });
    let refusal = with_authenticated_indexed_regex_url_project(
        &manifest_path,
        &unselected_regex,
        &unselected_url,
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(refusal[0].code, "SPX-P106");

    fs::write(root.path().join("src/app.spx"), &source).unwrap();
    let unselected_regex =
        ["regex.drop", "regex.match"].map(|import_id| IndexedProjectRegexRegistrySelection {
            source_path: "src/app.spx",
            source: &source,
            import_id,
            index_bytes: regex_json.as_bytes(),
            package: regex_package,
        });
    let refusal = with_authenticated_indexed_regex_url_project(
        &manifest_path,
        &unselected_regex,
        &url,
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(refusal[0].code, "SPX-B140");

    fs::write(root.path().join("src/app.spx"), &source).unwrap();
    let untrusted_dependency = RI13_MANIFEST.replace("url = [\"=2.5.8\"]", "url = [\"=2.5.7\"]");
    fs::write(&manifest_path, untrusted_dependency).unwrap();
    let refusal =
        with_authenticated_indexed_regex_url_project(&manifest_path, &regex, &url, |_| Ok(()))
            .unwrap_err();
    assert_eq!(refusal[0].code, "SPX-H006");

    let unsupported_profile =
        RI13_MANIFEST.replace("profile = \"source-local-future-indexed-rust.v1\"\n", "");
    fs::write(&manifest_path, unsupported_profile).unwrap();
    let refusal =
        with_authenticated_indexed_regex_url_project(&manifest_path, &regex, &url, |_| Ok(()))
            .unwrap_err();
    assert_eq!(refusal[0].code, "SPX-J100");
    assert_eq!(
        refusal[0].message,
        "Package Manifest v1 rust_async requires a source-local-future profile and one valid stable ID"
    );
}
