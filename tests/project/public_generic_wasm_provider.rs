//! Admission and artifact derivation for the compiler-owned public-generic
//! Wasm provider. The dedicated revision product emits the closed provider;
//! legacy Web, npm, native, and transport publication routes remain separate
//! and fail closed for this internal profile.

use crate::image_project::ProjectFixture;
use semaprax::project::{
    render_project_lock, with_authenticated_project, ManifestLayout, ProjectManifest,
    ProjectProfile, PACKAGE_MANIFEST_SCHEMA, PROJECT_SCHEMA_V20,
};

const MANIFEST: &str = "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"public-generic-provider\"\nversion = \"1.0.0\"\nprofile = \"public-generic-wasm-provider.v1\"\n\n[modules]\nentry = \"provider.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"provider.tests\"]\n\n[exports]\nweb = [\"provider.transform\"]\n";

const APP: &str = r#"module provider.app;

@id("provider.leaf")
record Leaf {
    @id("provider.leaf.head")
    head: Bytes,
    @id("provider.leaf.tail")
    tail: Bytes,
}

@id("provider.envelope")
record Envelope<T> {
    @id("provider.envelope.payload")
    payload: T,
    @id("provider.envelope.marker")
    marker: i64,
}

@id("provider.transform")
fn transform(value: own Envelope<Leaf>) -> Envelope<Leaf> { value }

@id("provider.app.main")
fn main() -> i64 { 0 }
"#;

const TESTS: &str = r#"module provider.tests;

@id("provider.tests.main")
fn main() -> i64 { 0 }
"#;

fn provider_fixture(label: &str, manifest: &str, app: &str) -> ProjectFixture {
    ProjectFixture::from_sources(
        &format!("pg-provider-{label}"),
        manifest,
        &[("src/app.spx", app), ("src/tests.spx", TESTS)],
    )
}

#[test]
fn package_manifest_selects_one_separate_v20_provider_contract() {
    let manifest = ProjectManifest::parse(MANIFEST).unwrap();
    assert_eq!(manifest.manifest_schema(), PACKAGE_MANIFEST_SCHEMA);
    assert_eq!(manifest.schema(), PROJECT_SCHEMA_V20);
    assert_eq!(manifest.layout(), ManifestLayout::Tables);
    assert_eq!(
        manifest.project_profile(),
        ProjectProfile::PublicGenericWasmProviderV1
    );
    assert_eq!(manifest.web_exports(), ["provider.transform"]);
    assert!(manifest.capabilities().is_empty());
    assert!(manifest.command().is_none());
    assert_eq!(manifest.to_canonical_toml(), MANIFEST);
}

#[test]
fn checked_generic_endpoint_is_retained_replayed_and_lock_bound() {
    let fixture = provider_fixture("admitted", MANIFEST, APP);
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        snapshot.check()?;
        let endpoint = snapshot.public_generic_wasm_provider_endpoint_v1()?;
        let replayed = snapshot
            .retain_revision()
            .public_generic_wasm_provider_endpoint_v1()?;

        assert_eq!(endpoint.export_id(), "provider.transform");
        assert_eq!(endpoint.export_name(), "transform");
        assert_eq!(endpoint.descriptor_bytes(), replayed.descriptor_bytes());
        assert_eq!(
            endpoint.descriptor().descriptor_digest(),
            replayed.descriptor().descriptor_digest()
        );
        assert_eq!(endpoint.subject().input().owned_leaves.len(), 2);
        assert_eq!(endpoint.subject().settlement().obligations().len(), 2);
        assert_eq!(
            endpoint.subject().input().term,
            endpoint.subject().result().term
        );

        let lock: serde_json::Value =
            serde_json::from_str(&render_project_lock(snapshot)?).unwrap();
        assert_eq!(lock["payload"]["package"]["contract"], PROJECT_SCHEMA_V20);
        assert_eq!(
            lock["payload"]["package"]["profile"],
            "public-generic-wasm-provider.v1"
        );
        assert_eq!(
            lock["payload"]["interface"]["kind"],
            "public-generic-wasm-provider.v1"
        );
        assert_eq!(
            lock["payload"]["interface"]["digest"],
            endpoint.descriptor().descriptor_digest()
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn retained_revision_deterministically_emits_the_closed_provider_artifact() {
    let fixture = provider_fixture("artifact", MANIFEST, APP);
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let retained = snapshot.retain_revision();
        let first = retained.public_generic_wasm_provider_artifact_v1()?;
        let second = retained.public_generic_wasm_provider_artifact_v1()?;

        assert_eq!(first.wasm(), second.wasm());
        assert_eq!(first.descriptor_bytes(), second.descriptor_bytes());
        assert_eq!(first.binding_bytes(), second.binding_bytes());
        assert_eq!(first.artifact_digest(), second.artifact_digest());
        assert_eq!(first.binding_digest(), second.binding_digest());
        first.verify().map_err(|error| vec![error])?;

        let mut imports = 0usize;
        for payload in wasmparser::Parser::new(0).parse_all(first.wasm()) {
            if matches!(payload.unwrap(), wasmparser::Payload::ImportSection(_)) {
                imports += 1;
            }
        }
        assert_eq!(imports, 0, "the provider must not gain ambient imports");
        Ok(())
    })
    .unwrap();
}

#[test]
fn every_artifact_route_fails_closed_without_creating_output() {
    let fixture = provider_fixture("closed", MANIFEST, APP);
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        let inline = snapshot.build_web_inline(16 * 1024 * 1024).unwrap_err();
        assert_eq!(inline[0].code, "SPX-W120");
        assert_eq!(
            inline[0].message,
            "public-generic-wasm-provider.v1 has a compiler API for its Core Wasm provider, but no Web package yet"
        );
        let npm_inline = snapshot.build_npm_inline(16 * 1024 * 1024).unwrap_err();
        assert_eq!(npm_inline[0].code, "SPX-W120");
        assert_eq!(
            npm_inline[0].message,
            "public-generic-wasm-provider.v1 has no npm/package provider route yet"
        );

        for (name, errors) in [
            (
                "web",
                snapshot.build_web(&fixture.path().join("web")).unwrap_err(),
            ),
            (
                "npm",
                snapshot.build_npm(&fixture.path().join("npm")).unwrap_err(),
            ),
            (
                "native",
                snapshot
                    .build_native(&fixture.path().join("native"))
                    .unwrap_err(),
            ),
        ] {
            assert_eq!(errors.len(), 1, "{name}: {errors:#?}");
            assert!(
                errors[0]
                    .message
                    .contains("public-generic-wasm-provider.v1"),
                "{name}: {}",
                errors[0]
            );
            assert!(!fixture.path().join(name).exists(), "{name} mutated output");
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn wrong_export_count_and_non_generic_shape_are_rejected_before_revision() {
    let no_export = MANIFEST.replace("web = [\"provider.transform\"]", "web = []");
    let fixture = provider_fixture("no-export", &no_export, APP);
    let errors = with_authenticated_project(&fixture.manifest(), |_snapshot| Ok(())).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].code, "SPX-J100");

    let two_exports = MANIFEST.replace(
        "web = [\"provider.transform\"]",
        "web = [\"provider.transform\", \"provider.transform-again\"]",
    );
    let two_export_app = APP.replace(
        "@id(\"provider.app.main\")",
        "@id(\"provider.transform-again\")\nfn transform_again(value: own Envelope<Leaf>) -> Envelope<Leaf> { value }\n\n@id(\"provider.app.main\")",
    );
    let fixture = provider_fixture("two-exports", &two_exports, &two_export_app);
    let errors = with_authenticated_project(&fixture.manifest(), |_snapshot| Ok(())).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].code, "SPX-J105");

    let scalar_app = APP.replace(
        "fn transform(value: own Envelope<Leaf>) -> Envelope<Leaf> { value }",
        "fn transform(value: i64) -> i64 { value }",
    );
    let fixture = provider_fixture("scalar", MANIFEST, &scalar_app);
    let errors = with_authenticated_project(&fixture.manifest(), |_snapshot| Ok(())).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].code, "SPX-PG706");
}

#[test]
fn checked_program_drift_changes_the_bound_descriptor_identity() {
    let first = provider_fixture("drift-a", MANIFEST, APP);
    let changed = APP.replace("fn main() -> i64 { 0 }", "fn main() -> i64 { 1 }");
    let second = provider_fixture("drift-b", MANIFEST, &changed);
    let identity = |fixture: &ProjectFixture| {
        with_authenticated_project(&fixture.manifest(), |snapshot| {
            let endpoint = snapshot.public_generic_wasm_provider_endpoint_v1()?;
            Ok((
                snapshot.project_revision().to_owned(),
                endpoint.descriptor().descriptor_digest(),
                endpoint.descriptor_bytes().to_vec(),
            ))
        })
        .unwrap()
    };
    let first = identity(&first);
    let second = identity(&second);
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
    assert_ne!(first.2, second.2);
}
