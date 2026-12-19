//! Physical observations belong to the independently linked consumer.
use super::*;

#[test]
fn opt_forward_replays_both_hops_and_observes_guarded_results() {
    let rustc = std::env::var("RUSTC").unwrap();
    let clang = std::env::var("CLANG").unwrap();
    let version = Command::new(&rustc).arg("--version").output().unwrap();
    let version = std::str::from_utf8(&version.stdout).unwrap().trim();
    let root = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("opt-forward-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    let manifest = root.join("semaprax.toml");
    std::fs::write(
        &manifest,
        MANIFEST.replace("[\"interop.add\"]", "[\"interop.add\", \"interop.wrap\"]"),
    )
    .unwrap();
    std::fs::write(root.join("src/tests.spx"), TESTS).unwrap();
    let (declared, law) = review();
    let mut previous = None;
    for (label, provider, expected, body) in [
        ("honest", CORRECT, Some(42), "add(left, right)"),
        ("out-of-range", BAD, None, "add(left, right)"),
        ("in-range-wrong", WEAK, Some(0), "add(left, right)"),
        ("swapped", CORRECT, None, "add(right, left)"),
    ] {
        let source = canonical(&format!("{APP}\n@id(\"interop.wrap\") fn wrap(left:i64,right:i64) -> i64 uses {{ host.math }} {{ {body} }}\n"),"src/app.spx");
        std::fs::write(root.join("src/app.spx"), &source).unwrap();
        let index = index_for(provider, version);
        let replay = RustApiIndex::replay(&index).unwrap();
        let digest = raw_digest(provider);
        let selected = IndexedProjectScalarSelection {
            source_path: "src/app.spx",
            source: &source,
            selection: IndexedScalarSelection {
                import_id: "host.add",
                index_bytes: &index,
                package_source_bytes: provider,
                package: SelectedPackage {
                    cargo_alias: "fixture_math",
                    name: "fixture_math",
                    version: "0.0.1",
                    source_sha256: &digest,
                    target: target_triple().unwrap(),
                    feature_digest: replay.feature_digest(),
                    stable_rustc_version: version,
                },
            },
        };
        let output = root.join(label);
        reset_build_observer();
        let (bundle, _) = build_guarded_indexed_project_native_rust_sdk(
            &manifest,
            &[selected],
            GuardedForeignLawSelection {
                import_id: "host.add",
                declared: &declared,
                law: &law,
            },
            &output,
        )
        .unwrap();
        let bindings = prepare_project_bindings(&[selected]).unwrap();
        semaprax::project::with_authenticated_indexed_rust_project(
            &manifest,
            &bindings,
            |snapshot| {
                let rev = snapshot.retain_revision();
                let import = rev
                    .entry_program()
                    .interfaces
                    .iter()
                    .flat_map(|i| &i.imports)
                    .find(|i| i.id.as_str() == "host.add")
                    .unwrap();
                let plan = crate::indexed_binding::prepare_indexed_scalar_binding(
                    import,
                    &index,
                    selected.selection.package,
                    import.rust_path.as_deref().unwrap(),
                )
                .map_err(|e| vec![e])?;
                let caller = rev.foreign_caller_certificate(
                    "interop.add",
                    &plan,
                    plan.target.as_str(),
                    bundle.manifest_digest(),
                    &declared,
                    &law,
                )?;
                let evidence = bundle.bind_guarded_foreign_caller(&rev, caller)?;
                if label == "swapped" {
                    assert!(evidence.forwarding_review(&rev, "interop.wrap").is_err());
                    return Ok(());
                }
                let doc = evidence.forwarding_review(&rev, "interop.wrap")?;
                evidence.verify_forwarding_review(&rev, "interop.wrap", &doc)?;
                let view: Value = serde_json::from_str(&doc).unwrap();
                assert_eq!(
                    view["path"],
                    serde_json::json!(["interop.wrap", "interop.add", "host.add"])
                );
                assert_eq!(view["conditions"].as_array().unwrap().len(), 4);
                assert_eq!(view["frontier"]["feature_digest"], replay.feature_digest());
                assert_eq!(view["frontier"]["package_source_sha256"], digest);
                assert_eq!(view["frontier"]["target"], target_triple().unwrap());
                assert!(view["frontier"]["project_lock_digest"].is_string());
                assert!(evidence.forwarding_review(&rev, "interop.add").is_err());
                let forged = doc.replace(
                    "\"foreign_internals_proved\":false",
                    "\"foreign_internals_proved\":true",
                );
                assert!(evidence
                    .verify_forwarding_review(&rev, "interop.wrap", &forged)
                    .is_err());
                if let Some(old) = previous.replace(doc.clone()) {
                    assert!(evidence
                        .verify_forwarding_review(&rev, "interop.wrap", &old)
                        .is_err());
                }
                let path = output.join("src/lib.rs");
                let bytes = std::fs::read(&path).unwrap();
                let mut changed = bytes.clone();
                changed[0] ^= 1;
                std::fs::write(&path, changed).unwrap();
                assert!(evidence
                    .verify_forwarding_review(&rev, "interop.wrap", &doc)
                    .is_err());
                std::fs::write(&path, bytes).unwrap();
                evidence.verify_forwarding_review(&rev, "interop.wrap", &doc)
            },
        )
        .unwrap();
        if label == "swapped" {
            continue;
        }
        let assertion=match expected {
            Some(value)=>format!("let value=sdk.spx_interop_dot_wrap(20,22).unwrap();assert_eq!(value,{value});assert_eq!(value==20+22,{});",label=="honest"),
            None=>r#"match sdk.spx_interop_dot_wrap(20,22){
                Err(indexed_sdk::NativeRustSdkCallError::Semantic{domain_id,code,class,retryable})
                 if domain_id=="host.math.v1" && code.get()==40909 && class==indexed_sdk::NativeRustSdkStatusClass::Import && !retryable=>{},
                other=>panic!("bad return: {other:?}"),
            }"#.to_owned(),
        };
        let consumer=format!("fn main(){{let mut sdk=indexed_sdk::indexed_scalar_sdk(&[\"host.math\"]).unwrap();{assertion}}}");
        assert_eq!(
            run_published_sdk_with_consumer(&rustc, &clang, &root, &output, &consumer),
            0
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}
