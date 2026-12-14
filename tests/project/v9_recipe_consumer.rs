//! Execute the published colliding-record packages in Node.
#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::{Path, PathBuf};

use semaprax::project::{with_authenticated_project, ProjectNpmBuild, MAX_PROJECT_NPM_BUILD_BYTES};

use crate::flat_record_product as subject;
use crate::owned_npm_publication;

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
        let descriptor = snapshot.flat_owned_record_api_descriptor()?;
        let build = snapshot.build_npm_inline(MAX_PROJECT_NPM_BUILD_BYTES)?;
        build.verify().unwrap();
        ProjectNpmBuild::inspect_envelope(build.envelope(), MAX_PROJECT_NPM_BUILD_BYTES).unwrap();
        let envelope: serde_json::Value = serde_json::from_str(build.envelope()).unwrap();
        assert_eq!(envelope["schema"], "semaprax.project-npm-build.v8");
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
fn published_colliding_record_packages_preserve_identity_values_and_recovery() {
    let root = crate::temp_dir::reserve_in(&std::env::temp_dir(), "v9-consumer")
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
        before_facts["exports"][1]["result"]["record_source_name"],
        "Payload"
    );
    assert_eq!(
        after_facts["exports"][1]["result"]["record_source_name"],
        "RenamedPayload"
    );
    after_facts["exports"][1]["result"]["record_source_name"] =
        serde_json::Value::String("Payload".to_owned());
    assert_eq!(
        before_facts, after_facts,
        "no other descriptor fact may change during a display-only rename"
    );
    owned_npm_publication::run_consumer(
        &root,
        retained,
        include_bytes!("../project_v9_recipe_consumer_v1/consumer.mjs"),
        b"v9-recipe-consumer-ok\n",
        &["original", "renamed"],
        &[],
        &["app.spx", "left.spx", "right.spx", "tests.spx"],
    );
}
