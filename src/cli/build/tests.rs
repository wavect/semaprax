use super::super::project::strings;
use super::*;

#[test]
fn internal_strings_profile_is_explicit_and_source_only() {
    let options = parse(&strings(&[
        "app.spx",
        "--target",
        "web",
        "--profile",
        "internal-strings-v1",
        "--export=--profile",
    ]))
    .unwrap();
    assert_eq!(options.profile.as_deref(), Some("internal-strings-v1"));
    assert_eq!(options.exports, strings(&["--profile"]));
    for arguments in [
        strings(&[
            "app.spx",
            "--target",
            "web",
            "--profile",
            "internal-strings-v1",
        ]),
        strings(&[
            "app.spx",
            "--profile",
            "internal-strings-v1",
            "--export",
            "main",
        ]),
        strings(&[
            "--target",
            "web",
            "--profile",
            "internal-strings-v1",
            "--export",
            "main",
        ]),
        strings(&[
            "app.spx",
            "--target",
            "web",
            "--profile",
            "unknown",
            "--export",
            "main",
        ]),
        strings(&[
            "app.spx",
            "--target",
            "web",
            "--profile",
            "internal-strings-v1",
            "--profile",
            "internal-strings-v1",
            "--export",
            "main",
        ]),
        strings(&[
            "app.spx",
            "--target",
            "web",
            "--export",
            "--profile",
            "internal-strings-v1",
        ]),
    ] {
        assert!(parse(&arguments).is_err());
    }
    assert!(parse(&strings(&["app.spx", "--target", "web"]))
        .unwrap()
        .profile
        .is_none());
}

#[test]
fn native_text_build_omits_export_profile_while_web_requires_exports() {
    let native = parse(&strings(&[
        "lines.spx",
        "--target",
        "native",
        "--output",
        "lines",
    ]))
    .unwrap();
    assert_eq!(native.target, "native");
    assert!(native.profile.is_none());
    for profile in ["text-toolkit-v1", "internal-strings-v1"] {
        assert_eq!(
            parse(&strings(&[
                "lines.spx",
                "--target",
                "native",
                "--profile",
                profile
            ]))
            .err(),
            Some(2)
        );
        let web = parse(&strings(&[
            "lines.spx",
            "--target",
            "web",
            "--profile",
            profile,
            "--export",
            "lines.report",
        ]))
        .unwrap();
        assert_eq!(web.profile.as_deref(), Some(profile));
        assert_eq!(
            parse(&strings(&[
                "lines.spx",
                "--target",
                "web",
                "--profile",
                profile
            ]))
            .err(),
            Some(2)
        );
    }
}

#[test]
fn repeated_scalar_exports_preserve_caller_order() {
    let options = parse(&strings(&[
        "calculator.spx",
        "--target",
        "web",
        "--export",
        "calculator.subtract",
        "--export",
        "calculator.add",
        "-o",
        "site",
    ]))
    .unwrap();
    assert_eq!(
        options.input,
        BuildInput::Source(PathBuf::from("calculator.spx"))
    );
    assert_eq!(options.output, Some(PathBuf::from("site")));
    assert_eq!(
        options.exports,
        strings(&["calculator.subtract", "calculator.add"])
    );

    let hyphenated = parse(&strings(&[
        "calculator.spx",
        "--target",
        "web",
        "--export",
        "-x",
        "--export=--target",
    ]))
    .unwrap();
    assert_eq!(hyphenated.exports, strings(&["-x", "--target"]));
}

#[test]
fn rejects_unknown_repeated_and_cross_target_flags() {
    assert!(parse(&strings(&["app.spx", "--unknown", "x"])).is_err());
    assert!(parse(&strings(&[
        "app.spx", "--target", "web", "--target", "wasm",
    ]))
    .is_err());
    assert!(parse(&strings(&[
        "app.spx", "--target", "native", "--export", "app.main",
    ]))
    .is_err());
}

#[test]
fn dev_is_opt_in_and_only_for_native_source_files() {
    assert!(!parse(&strings(&["app.spx"])).unwrap().dev);
    let dev = parse(&strings(&["app.spx", "--target", "native", "--dev"])).unwrap();
    assert!(dev.dev);
    assert_eq!(dev.target, "native");
    for arguments in [
        &["app.spx", "--dev", "--dev"][..],
        &["app.spx", "--dev", "--target", "web"],
        &["app.spx", "--dev", "--target", "wasm", "--certify"],
        &["app.spx", "--dev", "--export", "app.main"],
        &["app.spx", "--dev", "--profile", "byte-partition-v1"],
        &["semaprax.toml", "--dev", "--target", "native"],
        &["app.spx", "--target", "web", "--export", "--dev"],
    ] {
        assert_eq!(parse(&strings(arguments)).err(), Some(2), "{arguments:?}");
    }
}

#[test]
fn project_selectors_do_not_confuse_legacy_sources() {
    let implicit = parse(&[]).unwrap();
    assert_eq!(
        implicit.input,
        BuildInput::Project(PathBuf::from(DEFAULT_MANIFEST))
    );
    assert_eq!(implicit.target, "web");
    assert_eq!(implicit.output, None);

    let explicit = parse(&strings(&[
        "--manifest-path",
        "fixtures/semaprax.toml",
        "--target",
        "web",
        "-o",
        "site",
    ]))
    .unwrap();
    assert_eq!(
        explicit.input,
        BuildInput::Project(normalize_project_path(PathBuf::from(
            "fixtures/semaprax.toml"
        )))
    );
    assert_eq!(explicit.output, Some(PathBuf::from("site")));
    let directory = std::env::temp_dir().join(format!(
        "semaprax-build-directory-operand-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let from_directory = parse(&[directory.to_string_lossy().into_owned()]).unwrap();
    assert_eq!(
        from_directory.input,
        BuildInput::Project(directory.join(DEFAULT_MANIFEST))
    );
    assert_eq!(from_directory.target, "web");
    std::fs::remove_dir(&directory).unwrap();
    assert!(parse(&strings(&["app.spx", "--manifest-path", DEFAULT_MANIFEST,])).is_err());
    assert!(parse(&strings(&[
        DEFAULT_MANIFEST,
        "--target",
        "web",
        "--export",
        "app.main",
    ]))
    .is_err());

    let npm = parse(&strings(&[
        "--manifest-path",
        "fixtures/semaprax.toml",
        "--target",
        "npm",
        "-o",
        "package",
    ]))
    .unwrap();
    assert_eq!(npm.target, "npm");
    assert_eq!(npm.output, Some(PathBuf::from("package")));
    assert!(matches!(npm.input, BuildInput::Project(_)));
    assert!(parse(&strings(&["app.spx", "--target", "npm"])).is_err());
    assert!(parse(&strings(&[
        "--manifest-path",
        DEFAULT_MANIFEST,
        "--target",
        "npm",
        "--export",
        "app.main",
    ]))
    .is_err());

    let rust = parse_with_capabilities(
        &strings(&[
            "--manifest-path",
            "fixtures/semaprax.toml",
            "--target",
            "rust",
            "-o",
            "sdk",
        ]),
        true,
    )
    .unwrap();
    assert_eq!(rust.target, "rust");
    assert_eq!(rust.output, Some(PathBuf::from("sdk")));
    assert!(matches!(rust.input, BuildInput::Project(_)));
    assert!(parse(&strings(&["app.spx", "--target", "rust"])).is_err());
    assert!(parse(&strings(&[
        "--manifest-path",
        DEFAULT_MANIFEST,
        "--target",
        "rust",
        "--export",
        "app.main",
    ]))
    .is_err());
    let normalized = absolute_rust_output(Path::new("dist/rust")).unwrap();
    assert!(normalized.is_absolute());
    assert!(normalized.ends_with(Path::new("dist/rust")));
    assert!(absolute_rust_output(Path::new("dist/../rust")).is_err());
}

#[test]
fn json_and_capability_selected_target_catalogs_are_explicit() {
    let source = parse(&strings(&["app.spx", "--json"])).unwrap();
    assert!(source.json);
    assert_eq!(source.target, "native");
    assert!(parse(&strings(&[
        "semaprax.toml",
        "--target",
        "native-callable",
        "--function",
        "app.main",
    ]))
    .is_err());
    assert!(parse(&strings(&["semaprax.toml", "--target", "rust"])).is_err());
    assert!(
        parse_with_capabilities(&strings(&["semaprax.toml", "--target", "rust"]), true,).is_ok()
    );
}

#[test]
fn rust_output_binds_the_existing_parent_canonical_spelling() {
    let current = std::env::current_dir().unwrap();
    let output = current.join("semaprax-rust-output-binding-test");
    let bound = bind_rust_output_parent(&output).unwrap();
    #[cfg(windows)]
    assert_eq!(
        bound,
        current
            .canonicalize()
            .unwrap()
            .join("semaprax-rust-output-binding-test")
    );
    #[cfg(not(windows))]
    assert_eq!(bound, output);
}
