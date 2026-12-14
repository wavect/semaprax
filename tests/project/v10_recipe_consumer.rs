//! Authored real Project/npm evidence. Native assertions stop at a rejecting
//! publisher handoff. Only the npm package is published and executed.
#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::{Path, PathBuf};

use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    with_authenticated_project, ProjectNativeRustPackageMode, ProjectNpmBuild,
    MAX_PROJECT_NPM_BUILD_BYTES,
};

use crate::owned_npm_publication;
#[path = "../support/owned_utf8_product.rs"]
mod subject;

fn publish(root: &Path, renamed: bool, retained: &mut Vec<(PathBuf, Vec<u8>)>) -> Vec<u8> {
    fs::create_dir(root).unwrap();
    let manifest = subject::write_project(root, renamed);
    for relative in [
        "semaprax.toml",
        "src/app.spx",
        "src/left.spx",
        "src/right.spx",
        "src/tests.spx",
    ] {
        let path = root.join(relative);
        retained.push((path.clone(), fs::read(path).unwrap()));
    }
    with_authenticated_project(&manifest, |snapshot| {
        let revision = snapshot.retain_revision();
        let linked = revision.public_api_program();
        assert_eq!(linked.functions.len(), 6);
        for (id, expected_name) in [
            ("helper.left\u{8}\u{c}\u{7f}\u{85}", "finish"),
            (
                "helper.right",
                if renamed { "renamed_finish" } else { "finish" },
            ),
        ] {
            let helper = linked
                .functions
                .iter()
                .find(|function| function.id.as_str() == id)
                .unwrap();
            assert_eq!(helper.name, expected_name);
        }
        let descriptor = snapshot.owned_utf8_api_descriptor()?;
        let mut reached = false;
        let rejected = root.join("native-not-published");
        let errors = snapshot
            .build_rust_with(&rejected, |plan, requested| {
                reached = true;
                assert_eq!(plan.mode(), ProjectNativeRustPackageMode::OwnedUtf8);
                assert_eq!(plan.descriptor(), descriptor.canonical_bytes());
                assert_eq!(plan.descriptor_digest(), descriptor.digest());
                assert_eq!(plan.selected(), ["bytes.raw", "utf8.left", "utf8.right"]);
                assert!(!plan.provider().is_empty());
                assert_eq!(requested, rejected);
                Err(vec![Diagnostic::io(
                    "SPX-J114",
                    "test publisher intentionally refuses publication",
                )])
            })
            .unwrap_err();
        assert!(reached);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-J114");
        assert_eq!(
            errors[0].message,
            "test publisher intentionally refuses publication"
        );
        assert!(!rejected.exists());
        let build = snapshot.build_npm_inline(MAX_PROJECT_NPM_BUILD_BYTES)?;
        build.verify().unwrap();
        ProjectNpmBuild::inspect_envelope(build.envelope(), MAX_PROJECT_NPM_BUILD_BYTES).unwrap();
        let envelope: serde_json::Value = serde_json::from_str(build.envelope()).unwrap();
        assert_eq!(envelope["schema"], "semaprax.project-npm-build.v9");
        let recipe = envelope["semantic_recipe"].as_str().unwrap();
        assert_eq!(
            recipe
                .matches("@id(\"helper.left\\u{8}\\u{c}\\u{7f}\u{85}\")")
                .count(),
            1
        );
        assert_eq!(recipe.matches("@id(\"helper.right\")").count(), 1);
        let rows = owned_npm_publication::artifact_rows(&envelope);
        let output = root.join("package");
        owned_npm_publication::publish(snapshot, &manifest, &output, false)?;
        owned_npm_publication::verify_package(
            &output,
            rows,
            &descriptor.canonical_bytes(),
            &descriptor.digest(),
            retained,
        );
        Ok(descriptor.canonical_bytes())
    })
    .unwrap()
}

#[test]
fn published_imported_utf8_helpers_preserve_values_identity_and_recovery() {
    let root = crate::temp_dir::reserve_in(&std::env::temp_dir(), "v10-consumer")
        .canonicalize()
        .unwrap();
    let mut retained = Vec::new();
    let before = publish(&root.join("original"), false, &mut retained);
    let after = publish(&root.join("renamed"), true, &mut retained);
    assert_ne!(
        before, after,
        "presentation rename must alter its exact descriptor subject"
    );
    let mut before_facts: serde_json::Value = serde_json::from_slice(&before).unwrap();
    let mut after_facts: serde_json::Value = serde_json::from_slice(&after).unwrap();
    for key in [
        "project_revision",
        "workspace_revision",
        "project_graph_digest",
    ] {
        assert!(before_facts[key].is_string());
        assert!(after_facts[key].is_string());
        assert_ne!(before_facts[key], after_facts[key]);
        before_facts[key] = serde_json::Value::Null;
        after_facts[key] = serde_json::Value::Null;
    }
    assert_eq!(
        before_facts, after_facts,
        "no other descriptor fact may change during a display-only rename"
    );
    owned_npm_publication::run_consumer(
        &root,
        retained,
        include_bytes!("../project_v10_recipe_consumer_v1/consumer.mjs"),
        b"v10-recipe-consumer-ok\n",
        &["original", "renamed"],
        &[],
        &["app.spx", "left.spx", "right.spx", "tests.spx"],
    );
}
