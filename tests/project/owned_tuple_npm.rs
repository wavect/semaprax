//! Authored npm counterpart to the provisioned native mixed-borrow consumer.
//! Real engine-entry observations are not allocator or native-context evidence.
#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

use semaprax::project::{with_authenticated_project, ProjectNpmBuild, MAX_PROJECT_NPM_BUILD_BYTES};
use std::fs;
use std::path::{Path, PathBuf};

use crate::owned_npm_publication;
use crate::owned_tuple_product as subject;

fn publish(root: &Path, flat: bool, retained: &mut Vec<(PathBuf, Vec<u8>)>) {
    fs::create_dir(root).unwrap();
    let manifest = subject::write_project(root, flat);
    for relative in ["semaprax.toml", "src/app.spx", "src/tests.spx"] {
        let path = root.join(relative);
        retained.push((path.clone(), fs::read(path).unwrap()));
    }
    with_authenticated_project(&manifest, |snapshot| {
        let (descriptor, digest) = if flat {
            let descriptor = snapshot.flat_owned_record_api_descriptor()?;
            (descriptor.canonical_bytes(), descriptor.digest())
        } else {
            let descriptor = snapshot.public_api_descriptor()?;
            (descriptor.canonical_bytes(), descriptor.digest())
        };
        let build = snapshot.build_npm_inline(MAX_PROJECT_NPM_BUILD_BYTES)?;
        build.verify().unwrap();
        ProjectNpmBuild::inspect_envelope(build.envelope(), MAX_PROJECT_NPM_BUILD_BYTES).unwrap();
        let envelope: serde_json::Value = serde_json::from_str(build.envelope()).unwrap();
        assert_eq!(
            envelope["schema"],
            if flat {
                "semaprax.project-npm-build.v8"
            } else {
                "semaprax.project-npm-build.v7"
            }
        );
        let rows = owned_npm_publication::artifact_rows(&envelope);
        let output = root.join("package");
        owned_npm_publication::publish(snapshot, &manifest, &output, !flat)?;
        owned_npm_publication::verify_package(&output, rows, &descriptor, &digest, retained);
        Ok(())
    })
    .unwrap();
}

#[test]
fn published_v8_v9_mixed_borrow_tuples_match_native_consumer_boundaries() {
    let root = crate::temp_dir::reserve_in(&std::env::temp_dir(), "tuple-npm")
        .canonicalize()
        .unwrap();
    let mut retained = Vec::new();
    publish(&root.join("v8"), false, &mut retained);
    publish(&root.join("v9"), true, &mut retained);
    owned_npm_publication::run_consumer(
        &root,
        retained,
        include_bytes!("../project_owned_tuple_npm_v1/consumer.mjs"),
        b"project-owned-tuple-npm-ok\n",
        &["v8", "v9"],
        &[],
        &["app.spx", "tests.spx"],
    );
}
