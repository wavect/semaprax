use std::fs;
use std::path::Path;

use semaprax::hir::{self, function_value, FunctionInstanceId, ResolvedType};
use semaprax::{graph, project::ProjectProgram};

#[test]
fn generic_callback_dependency_links_targets_and_authenticates_graph() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/cross-language-v1/ailang/pipeline");
    let read = |name: &str| fs::read_to_string(source.join(name)).unwrap();
    let provider = read("provider.spx");
    let manifest = read("semaprax.toml");
    let app = read("src/app.spx");
    let tests = read("src/tests.spx");
    let fixture = crate::dependency_fixture::project(
        "generic-callback-dependency",
        "acme.pipeline",
        "vendor/pipeline.json",
        &provider,
        &manifest,
        &[("src/app.spx", &app), ("src/tests.spx", &tests)],
    );
    let project = ProjectProgram::load(&fixture.manifest()).unwrap();
    let program = project.program();
    let resolved = hir::resolve(program).unwrap();
    hir::validate(&resolved).unwrap();

    assert_eq!(resolved.function_instances.len(), 3);
    let targets = function_value::target_universe(&resolved);
    assert_eq!(
        targets.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
        ["consumer.add", "consumer.even", "consumer.increment"]
    );
    assert!(targets.iter().all(|target| target.effects.is_empty()));
    for (template, callback_index, expected) in [
        ("gc.map", 1, "consumer.increment"),
        ("gc.filter", 1, "consumer.even"),
        ("gc.fold", 2, "consumer.add"),
    ] {
        let instance = resolved
            .function_instances
            .iter()
            .find(|instance| instance.template.as_str() == template)
            .expect("linked generic callback instance");
        assert_eq!(instance.type_arguments, [ResolvedType::I64]);
        assert_eq!(
            instance.id,
            FunctionInstanceId::derive(&instance.template, &instance.type_arguments)
        );
        assert!(instance.function.effects.is_empty());
        let compatible = function_value::compatible_targets(
            &resolved,
            &instance.function.params[callback_index].ty,
        );
        assert_eq!(
            compatible.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
            [expected]
        );
    }

    let json = graph::to_json(program).unwrap();
    assert!(json.contains("semaprax.graph.v36"));
    assert!(json.contains("\"invoke\""));
    graph::verify_json(program, &json).unwrap();
    let forged = json.replace("consumer.increment", "consumer.foreign");
    assert_ne!(forged, json);
    assert!(graph::verify_json(program, &forged).is_err());
}

#[test]
fn generic_callback_program_lock_replays_and_detects_drift() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/cross-language-v1/ailang/pipeline");
    let read = |name: &str| fs::read_to_string(source.join(name)).unwrap();
    // Two providers with the same signature let the alias keep its local
    // spelling while its target changes.
    let provider = read("provider.spx").replace(
        "@id(\"gc.map\")",
        r#"@id("gc.other")
fn other<T>(values: own Vec<T>, callback: fn(T) -> T) -> Vec<T>
{
    values
}

@id("gc.map")"#,
    );
    let manifest = read("semaprax.toml");
    let app = read("src/app.spx");
    let tests = read("src/tests.spx");
    let fixture = crate::dependency_fixture::project(
        "generic-callback-program-lock",
        "acme.pipeline",
        "vendor/pipeline.json",
        &provider,
        &manifest,
        &[("src/app.spx", &app), ("src/tests.spx", &tests)],
    );
    let root = fixture.path();
    let cli = |args: &[&str]| crate::standalone_cli::cli(root, args);
    let first = cli(&["lock", "."]);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(json["schema"], "semaprax.program-lock.v1");
    assert_eq!(json["payload"]["subjects"][0]["version"], "1.0.0");
    assert_eq!(json["payload"]["entry"]["instance_count"], 3);
    assert_eq!(json["payload"]["test_main"], "consumer.tests.main");
    assert_eq!(cli(&["lock", "."]).stdout, first.stdout);
    assert!(cli(&["lock", ".", "--write"]).status.success());
    let lock = fs::read(root.join("semaprax.lock")).unwrap();
    assert_eq!(lock, first.stdout);
    assert!(cli(&["lock", ".", "--verify"]).status.success());

    for (bytes, code) in [
        ("{".to_owned(), "SPX-J124"),
        (
            r#"{"schema":"semaprax.project-lock.v1","payload":{}}"#.to_owned(),
            "SPX-J124",
        ),
        (
            String::from_utf8(lock.clone())
                .unwrap()
                .replacen("sha256:", "changed:", 1),
            "SPX-J123",
        ),
    ] {
        fs::write(root.join("semaprax.lock"), &bytes).unwrap();
        let bad = cli(&["lock", ".", "--verify"]);
        assert!(!bad.status.success() && bad.stdout.is_empty());
        assert!(
            crate::standalone_cli::stderr(&bad).contains(code),
            "{}",
            crate::standalone_cli::stderr(&bad)
        );
    }
    fs::write(root.join("semaprax.lock"), &lock).unwrap();

    let check_drift = |path: &str, changed: &str| {
        let file = root.join(path);
        let original = fs::read(&file).unwrap();
        fs::write(&file, changed).unwrap();
        let output = cli(&["lock", ".", "--verify"]);
        assert!(!output.status.success(), "{path} drift accepted");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("SPX-J123"), "{path}: {stderr}");
        assert_eq!(fs::read(root.join("semaprax.lock")).unwrap(), lock);
        fs::write(file, original).unwrap();
    };
    let format_source = |text: &str| {
        let parsed = semaprax::parse(text, "changed.spx").unwrap();
        semaprax::format::canonical(&parsed)
    };
    check_drift("src/app.spx", &app.replace("gc.map", "gc.other"));
    check_drift(
        "src/app.spx",
        &format_source(
            &app.replace("as map;", "as transform;")
                .replace("map<i64>(", "transform<i64>("),
        ),
    );
    check_drift(
        "src/app.spx",
        &format_source(&app.replace("as fold;", "as fold;\npermit { process.stdout.write }")),
    );
    fs::write(fixture.manifest(), format!("{manifest}\n")).unwrap();
    let noncanonical = cli(&["lock", ".", "--verify"]);
    assert!(!noncanonical.status.success());
    assert!(crate::standalone_cli::stderr(&noncanonical).contains("SPX-J100"));
    fs::write(fixture.manifest(), &manifest).unwrap();
    check_drift(
        "src/tests.spx",
        &format_source(&tests.replace("    0\n", "    1\n")),
    );
    check_drift(
        "semaprax.toml",
        &manifest.replace("version = \"0.1.0\"", "version = \"0.1.1\""),
    );

    let provider_path = root.join("dependency.spx");
    let changed = format_source(&provider.replace(
        "callback(values[index])",
        "callback(callback(values[index]))",
    ));
    assert_ne!(changed, provider);
    fs::write(&provider_path, changed).unwrap();
    let report = crate::dependency_fixture::report(&provider_path);
    let changed_body = crate::dependency_fixture::subject("acme.pipeline", "1.0.0", &report, &[]);
    check_drift("vendor/pipeline.json", &changed_body);
    fs::write(&provider_path, &provider).unwrap();
    let report = crate::dependency_fixture::report(&provider_path);
    let changed_version =
        crate::dependency_fixture::subject("acme.pipeline", "1.1.0", &report, &[]);
    check_drift("vendor/pipeline.json", &changed_version);
    assert!(cli(&["lock", ".", "--verify"]).status.success());
    // Mutate a held file after rendering, while the callback still owns the
    // operation. A successful callback cannot turn drift into evidence.
    let errors = semaprax::project::with_program_lock(
        &fixture.manifest(),
        false,
        |_| panic!("the scalar linker refuses this project"),
        |_, _, _, _| {
            fs::write(
                root.join("src/tests.spx"),
                tests.replace("    0\n", "    1\n"),
            )
            .unwrap();
            Ok(())
        },
    )
    .unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-J102"), "{errors:?}");
    fs::write(root.join("src/tests.spx"), &tests).unwrap();

    let subject = root.join("vendor/pipeline.json");
    let original = fs::read(&subject).unwrap();
    for (write, code) in [(false, "SPX-J102"), (true, "SPX-J103")] {
        let errors = semaprax::project::with_program_lock(
            &fixture.manifest(),
            write,
            |_| panic!("the scalar linker refuses this project"),
            |_, _, _, _| {
                let staged = root.join("vendor/replacement.json");
                fs::write(&staged, &changed_version).unwrap();
                fs::rename(staged, &subject).unwrap();
                Ok(())
            },
        )
        .unwrap_err();
        assert!(errors.iter().any(|e| e.code == code), "{errors:?}");
        assert_eq!(fs::read(root.join("semaprax.lock")).unwrap(), lock);
        fs::write(&subject, &original).unwrap();
    }
}

/// An editor joins its open texts with the package files. Saved text that it
/// replaces does not count, and a held input that changes ends the operation.
#[test]
fn generic_callback_overlay_joins_open_text_with_package_files() {
    use semaprax::project::{overlay_sources, ProjectFrontendSource, ProjectManifest};
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/cross-language-v1/ailang/pipeline");
    let read = |name: &str| fs::read_to_string(source.join(name)).unwrap();
    let fixture = crate::dependency_fixture::project(
        "generic-callback-overlay",
        "acme.pipeline",
        "vendor/pipeline.json",
        &read("provider.spx"),
        &read("semaprax.toml"),
        &[
            ("src/app.spx", &read("src/app.spx")),
            ("src/tests.spx", &read("src/tests.spx")),
        ],
    );
    let (root, path) = (fixture.path(), fixture.manifest());
    let manifest = ProjectManifest::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    let refusal = || {
        semaprax::project::with_authenticated_project(&path, |snapshot| snapshot.check().map(drop))
            .unwrap_err()
    };
    let errors = refusal();
    let expected = ProjectProgram::load(&path).unwrap().revision().to_owned();
    let app = fs::read_to_string(root.join("src/app.spx")).unwrap();
    let tests = fs::read_to_string(root.join("src/tests.spx")).unwrap();
    let own = [
        ProjectFrontendSource::new("src/app.spx", &app).unwrap(),
        ProjectFrontendSource::new("src/tests.spx", &tests).unwrap(),
    ];

    fs::write(root.join("src/app.spx"), "module consumer.app; fn").unwrap();
    let sources = overlay_sources(&path, &manifest, &own).unwrap();
    assert_eq!(sources.len(), 3);
    for invalid in [&own[..1], &sources[..]] {
        let Err(errors) = overlay_sources(&path, &manifest, invalid) else {
            panic!("accepted an invalid overlay")
        };
        assert!(errors.iter().any(|e| e.code == "SPX-J102"), "{errors:?}");
    }
    assert_eq!(sources[0].source(), app);
    let revision =
        ProjectProgram::with_overlay_after_refusal(&path, &manifest, &own, errors, |linked| {
            Ok(linked.revision().to_owned())
        })
        .unwrap();
    assert_eq!(revision, expected);

    fs::write(root.join("src/app.spx"), &app).unwrap();
    let drift =
        ProjectProgram::with_overlay_after_refusal(&path, &manifest, &own, refusal(), |_| {
            fs::write(root.join("src/tests.spx"), format!("{tests}\n")).unwrap();
            Ok(())
        })
        .unwrap_err();
    assert!(drift.iter().any(|e| e.code == "SPX-J102"), "{drift:?}");
}

#[cfg(feature = "unstable-workflow-profiling")]
#[test]
fn generic_callback_joined_handoff_replays_once() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/cross-language-v1/ailang/pipeline");
    let read = |name: &str| fs::read_to_string(source.join(name)).unwrap();
    let provider = read("provider.spx");
    let manifest = read("semaprax.toml");
    let app = read("src/app.spx");
    let tests = read("src/tests.spx");
    let fixture = crate::dependency_fixture::project(
        "generic-callback-replay-count",
        "acme.pipeline",
        "vendor/pipeline.json",
        &provider,
        &manifest,
        &[("src/app.spx", &app), ("src/tests.spx", &tests)],
    );
    let manifest = fixture.manifest();
    let count = semaprax::package_lock_v3::subject_replay_count;
    let before = count();
    let errors =
        semaprax::project::with_authenticated_project(&manifest, |snapshot| snapshot.check())
            .expect_err("scalar profile must refuse the callback project");
    assert!(ProjectProgram::may_follow(&errors), "{errors:?}");
    ProjectProgram::after_refusal(&manifest, errors).unwrap();
    assert_eq!(count() - before, 2);

    let before = count();
    let lock = semaprax::project::with_program_lock(
        &manifest,
        false,
        |_| panic!("scalar profile must refuse the callback project"),
        |_, _, lock, _| Ok(lock.to_owned()),
    )
    .unwrap();
    assert_eq!(count() - before, 1);
    let lock: serde_json::Value = serde_json::from_str(&lock).unwrap();
    let options = semaprax::project::ImageFacetOptions::new(1, 1024 * 1024).unwrap();
    let before = count();
    let page =
        semaprax::project::joined_instances(&manifest, "gc.map", None, None, options, |_| {
            panic!("scalar profile must refuse the callback project")
        })
        .unwrap();
    assert_eq!(count() - before, 1);
    let page: serde_json::Value = serde_json::from_str(&page).unwrap();
    assert_eq!(page["lock_digest"], lock["digest"]);
}
