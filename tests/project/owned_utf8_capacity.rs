//! Real Project admission/publication and Node String-output boundary evidence.
//! Project admission must reject oversized source before runtime entry.
#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

use semaprax::project::{with_authenticated_project, ProjectNpmBuild, MAX_PROJECT_NPM_BUILD_BYTES};
use std::fs;
use std::path::{Path, PathBuf};

use crate::owned_npm_publication;
#[path = "../support/owned_utf8_capacity.rs"]
mod subject;

fn prepare(root: &Path, byte_len: usize, retained: &mut Vec<(PathBuf, Vec<u8>)>) {
    let started = std::time::Instant::now();
    eprintln!("owned UTF-8 capacity {byte_len}: fixture construction started");
    fs::create_dir(root).unwrap();
    let manifest = subject::write_project(root, byte_len);
    eprintln!(
        "owned UTF-8 capacity {byte_len}: fixture constructed in {:?}",
        started.elapsed()
    );
    for name in ["semaprax.toml", "src/app.spx", "src/tests.spx"] {
        let path = root.join(name);
        retained.push((path.clone(), fs::read(path).unwrap()));
    }
    let output = root.join("package");
    let mut entered = false;
    let result = with_authenticated_project(&manifest, |snapshot| {
        eprintln!(
            "owned UTF-8 capacity {byte_len}: Project authenticated at {:?}",
            started.elapsed()
        );
        entered = true;
        assert!(
            byte_len <= 65_536,
            "oversized literal reached live Project authority"
        );
        let descriptor = snapshot.owned_utf8_api_descriptor()?;
        let facts: serde_json::Value =
            serde_json::from_slice(&descriptor.canonical_bytes()).unwrap();
        assert_eq!(facts["schema"], "semaprax.public-owned-utf8-api.v1");
        let exports = facts["exports"].as_array().unwrap();
        assert_eq!(exports.len(), 1);
        assert_eq!(exports[0]["stable_id"], "utf8.maximum");
        assert_eq!(exports[0]["result"], "owned-utf8");
        assert!(exports[0]["parameters"].as_array().unwrap().is_empty());
        let build = snapshot.build_npm_inline(MAX_PROJECT_NPM_BUILD_BYTES)?;
        build.verify().unwrap();
        ProjectNpmBuild::inspect_envelope(build.envelope(), MAX_PROJECT_NPM_BUILD_BYTES).unwrap();
        eprintln!(
            "owned UTF-8 capacity {byte_len}: build replayed at {:?}",
            started.elapsed()
        );
        let envelope: serde_json::Value = serde_json::from_str(build.envelope()).unwrap();
        assert_eq!(envelope["schema"], "semaprax.project-npm-build.v9");
        let rows = owned_npm_publication::artifact_rows(&envelope);
        owned_npm_publication::publish(snapshot, &manifest, &output, false)?;
        eprintln!(
            "owned UTF-8 capacity {byte_len}: published at {:?}",
            started.elapsed()
        );
        owned_npm_publication::verify_package(
            &output,
            rows,
            &descriptor.canonical_bytes(),
            &descriptor.digest(),
            retained,
        );
        Ok(())
    });
    if byte_len == 65_537 {
        let errors = result.unwrap_err();
        assert!(!entered, "plus-one must fail at Project admission");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-W110");
        assert_eq!(
            errors[0].message,
            "a Web build cannot compile a `string` value in function `maximum` yet: owned UTF-8 literal table exceeds 65536 bytes"
        );
        assert!(!output.exists());
        owned_npm_publication::inventory(root, &["semaprax.toml", "src"]);
    } else {
        result.unwrap();
        assert!(entered);
    }
    eprintln!(
        "owned UTF-8 capacity {byte_len}: complete in {:?}",
        started.elapsed()
    );
}

#[test]
fn actual_owned_string_minus_one_exact_and_plus_one_boundaries() {
    let root = crate::temp_dir::reserve_in(&std::env::temp_dir(), "owned-utf8-capacity")
        .canonicalize()
        .unwrap();
    let mut retained = Vec::new();
    for (label, length) in [
        ("minus-one", 65_535),
        ("exact", 65_536),
        ("plus-one", 65_537),
    ] {
        prepare(&root.join(label), length, &mut retained);
    }
    owned_npm_publication::run_consumer(
        &root,
        retained,
        include_bytes!("../project_owned_utf8_capacity_v1/consumer.mjs"),
        b"project-owned-utf8-capacity-ok\n",
        &["minus-one", "exact"],
        &["plus-one"],
        &["app.spx", "tests.spx"],
    );
}
