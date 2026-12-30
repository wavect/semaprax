use super::*;

const HOST_FILE: &str = r#"semaprax! { mod requests; exports ["requests.step"]; imports []; capabilities []; source file; }"#;
const SOURCE: &str = include_str!("../../../../examples/request-web/requests.spx");

#[test]
fn shared_module_refuses_missing_extra_and_invalid_inputs() {
    refused(
        inline(SOURCE_PREVIEW, HOST_FILE.as_bytes(), None),
        "SPX-INLINE002",
    );
    let missing =
        env::temp_dir().join(format!("semaprax-absent-module-{}.spx", std::process::id()));
    let missing = missing.to_str().unwrap();
    for input in [HOST_FILE, HOST] {
        refused(
            inline(
                &["preview", "--source", "--module", missing],
                input.as_bytes(),
                None,
            ),
            "SPX-INLINE002",
        );
    }
    for args in [
        &["preview", "--source", "--module"][..],
        &["preview", "--source", "--module", "x", "--module", "y"],
        &["preview", "--source", "--module", "--diagnostic-json"],
        &["preview", "--source", "--module", "x", "--extra"],
    ] {
        let output = inline(args, HOST_FILE.as_bytes(), None);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn shared_module_preview_uses_the_supplied_file() {
    let builder = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let root = env::temp_dir().join(format!("semaprax-shared-module-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("requests.spx");
    fs::write(&path, SOURCE).unwrap();
    let module = path.to_str().unwrap();
    for mode in ["--source", "--rust-api", "--bindings"] {
        let out = inline(
            &["preview", mode, "--module", module, "--diagnostic-json"],
            HOST_FILE.as_bytes(),
            Some(Path::new(&builder)),
        );
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        if mode == "--source" {
            assert_eq!(out.stdout, SOURCE.as_bytes());
        } else {
            assert!(!out.stdout.is_empty());
        }
    }
    refused(
        inline(
            &["preview", "--source", "--module", module],
            HOST.as_bytes(),
            Some(Path::new(&builder)),
        ),
        "SPX-INLINE002",
    );
    fs::write(&path, [0xff]).unwrap();
    refused(
        inline(
            &["preview", "--source", "--module", module],
            HOST_FILE.as_bytes(),
            Some(Path::new(&builder)),
        ),
        "SPX-INLINE002",
    );
    fs::remove_dir_all(root).unwrap();
}
