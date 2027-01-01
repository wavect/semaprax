//! Compiler-floor admission for the root manifest and public CLI routes.
use crate::cli_fixture::cli;
use crate::image_project::ProjectFixture;
use semaprax::project::ProjectManifest;
use std::fs;

const APP: &str = r#"module floor.app;
@id("floor.main") fn main() -> i64 { 0 }
"#;
const TESTS: &str = r#"module floor.tests;
@id("floor.tests.main") fn main() -> i64 { 0 }
"#;

fn manifest(floor: &str) -> String {
    format!(
        r#"schema = "semaprax.manifest.v1"

[package]
name = "floor"
version = "0.1.0"
minimum-compiler = "{floor}"

[modules]
entry = "floor.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["floor.tests"]

[exports]
web = ["floor.main"]
"#
    )
}

#[test]
fn minimum_compiler_admits_matching_and_older_versions() {
    for floor in [env!("CARGO_PKG_VERSION"), "0.0.0"] {
        let project = ProjectFixture::from_sources(
            "compiler-floor-admit",
            &manifest(floor),
            &[("src/app.spx", APP), ("src/tests.spx", TESTS)],
        );
        let output = cli(project.path(), &["check", "."]);
        assert!(
            output.status.success(),
            "{floor}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn minimum_compiler_refuses_all_root_routes_before_output_or_lock_change() {
    let required = "999999.0.0";
    let project = ProjectFixture::from_sources(
        "compiler-floor-future",
        &manifest(required),
        &[("src/app.spx", APP), ("src/tests.spx", TESTS)],
    );
    fs::create_dir(project.path().join("cache")).unwrap();
    let lock = project.path().join("semaprax.resolution-native64.json");
    fs::write(&lock, b"existing lock\n").unwrap();
    let before = project.inventory();
    for args in [
        &["check", "."][..],
        &["run", "."],
        &["test", "."],
        &["build", ".", "--target", "web", "-o", "web"],
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "native64",
            "--cache",
            "cache",
            "--write",
        ],
    ] {
        let output = cli(project.path(), args);
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {:?}", output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("SPX-J147"), "{args:?}: {stderr}");
        assert!(stderr.contains(required), "{args:?}: {stderr}");
        assert!(
            stderr.contains(env!("CARGO_PKG_VERSION")),
            "{args:?}: {stderr}"
        );
        assert_eq!(fs::read(&lock).unwrap(), b"existing lock\n");
        assert_eq!(project.inventory(), before, "{args:?}");
    }
    assert!(!project.path().join("web").exists());
}

#[test]
fn minimum_compiler_rejects_malformed_and_misplaced_versions() {
    let valid = manifest("0.1.0");
    for input in [
        manifest(""),
        manifest("1.2"),
        manifest("01.2.3"),
        manifest(">=1.2.3"),
        valid.replace(
            "minimum-compiler = \"0.1.0\"\n",
            "minimum-compiler = \"0.1.0\"\nminimum-compiler = \"0.1.0\"\n",
        ),
        valid.replace(
            "version = \"0.1.0\"\nminimum-compiler = \"0.1.0\"",
            "minimum-compiler = \"0.1.0\"\nversion = \"0.1.0\"",
        ),
    ] {
        let project = ProjectFixture::from_sources(
            "compiler-floor-invalid",
            &input,
            &[("src/app.spx", APP), ("src/tests.spx", TESTS)],
        );
        let output = cli(project.path(), &["check", "."]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("SPX-J100"),
            "{input}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn minimum_compiler_round_trips_across_table_layouts() {
    let v1 = manifest("0.0.0-rc.11+build.002");
    let v2 = include_str!("../../examples/native-law-project/semaprax.toml").replace(
        "\n\n[modules]",
        "\nminimum-compiler = \"0.0.0-rc.11+build.002\"\n\n[modules]",
    );
    for declared in [v1, v2] {
        let parsed = ProjectManifest::parse(&declared).unwrap();
        assert_eq!(parsed.minimum_compiler(), Some("0.0.0-rc.11+build.002"));
        assert_eq!(parsed.to_canonical_toml(), declared);
        let absent = declared.replace("minimum-compiler = \"0.0.0-rc.11+build.002\"\n", "");
        let parsed = ProjectManifest::parse(&absent).unwrap();
        assert_eq!(parsed.minimum_compiler(), None);
        assert_eq!(parsed.to_canonical_toml(), absent);
    }
}

#[test]
fn dependency_compiler_floors_bind_only_the_selected_closure() {
    use semaprax::package_lock_v3::{self, Coordinate, DependencyRequirement};

    let meaning = crate::dependency_fixture::report("examples/meaning.spx");
    let calculator = crate::dependency_fixture::report("examples/calculator.spx");
    let subject = |name: &str, version: &str, report: &str, deps: &[(&str, &str)], floor: &str| {
        let requirements = deps
            .iter()
            .map(|(package, range)| DependencyRequirement {
                package: (*package).to_owned(),
                range: (*range).to_owned(),
            })
            .collect::<Vec<_>>();
        package_lock_v3::create_subject_with_minimum_compiler(
            &Coordinate {
                package: name.to_owned(),
                version: version.to_owned(),
            },
            report,
            &requirements,
            &[],
            floor,
        )
        .unwrap()
    };
    let unused = subject("examples.meaning", "2.0.0", &meaning, &[], "999999.0.0");
    let current = env!("CARGO_PKG_VERSION");
    for (direct_floor, transitive_floor, rejected) in [
        ("0.0.0-rc.12+build.03", current, None),
        ("999999.0.0", "0.0.0", Some("examples.meaning@1.0.0")),
        ("0.0.0", "999999.0.0", Some("examples.calculator@1.0.0")),
    ] {
        let manifest = format!("{}\n[dependencies]\nexamples.meaning = \"^1.0.0\"\n\n[dependency-sources]\nexamples.calculator = \"vendor/calculator.json\"\nexamples.meaning = \"vendor/meaning.json\"\n", manifest("0.0.0"));
        let project = ProjectFixture::from_sources(
            "dependency-compiler-floor",
            &manifest,
            &[("src/app.spx", APP), ("src/tests.spx", TESTS)],
        );
        let root = project.path();
        fs::create_dir(root.join("vendor")).unwrap();
        fs::create_dir(root.join("cache")).unwrap();
        let direct = subject(
            "examples.meaning",
            "1.0.0",
            &meaning,
            &[("examples.calculator", "^1.0.0")],
            direct_floor,
        );
        let transitive = subject(
            "examples.calculator",
            "1.0.0",
            &calculator,
            &[],
            transitive_floor,
        );
        fs::write(root.join("vendor/meaning.json"), &direct).unwrap();
        fs::write(root.join("vendor/calculator.json"), &transitive).unwrap();
        for value in [&direct, &transitive, &unused] {
            let digest = crate::dependency_fixture::digest_hex(value);
            fs::write(root.join("cache").join(format!("{digest}.json")), value).unwrap();
        }
        let lock = root.join("semaprax.resolution-native64.json");
        if rejected.is_some() {
            fs::write(&lock, b"existing lock\n").unwrap();
        }
        for args in [
            &["check", "."][..],
            &[
                "resolve",
                "semaprax.toml",
                "--target",
                "native64",
                "--cache",
                "cache",
                "--write",
            ],
            &[
                "resolve",
                "semaprax.toml",
                "--target",
                "native64",
                "--cache",
                "cache",
                "--verify",
            ],
            &[
                "resolve",
                "semaprax.toml",
                "--target",
                "native64",
                "--cache",
                "cache",
                "--review",
                "semaprax.toml",
                "--baseline-cache",
                "cache",
            ],
        ] {
            let before = project.inventory();
            let output = cli(root, args);
            let stderr = String::from_utf8_lossy(&output.stderr);
            if let Some(coordinate) = rejected {
                assert!(!output.status.success(), "{coordinate}: {args:?}");
                assert!(output.stdout.is_empty());
                assert!(
                    stderr.contains("SPX-J147")
                        && stderr.contains(coordinate)
                        && stderr.contains("999999.0.0")
                        && stderr.contains(current),
                    "{args:?}: {stderr}"
                );
            } else {
                assert!(output.status.success(), "{args:?}: {stderr}");
            }
            if rejected.is_some() || !args.contains(&"--write") {
                assert_eq!(project.inventory(), before);
            } else {
                let pin = fs::read_to_string(&lock).unwrap();
                for selected in [&direct, &transitive] {
                    assert!(pin.contains(&crate::dependency_fixture::digest_hex(selected)));
                }
            }
        }
    }
}

#[test]
fn dependency_compiler_claim_replays_without_granting_compatibility() {
    use semaprax::package_lock_v3::{
        self as lock, verify_dependency_subject_with_minimum_compiler as inspect,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let make = |extra: &[&str]| {
        let mut args = vec![
            "package",
            "subject",
            "examples/meaning.spx",
            "--version",
            "1.0.0",
        ];
        args.extend_from_slice(extra);
        cli(root, &args)
    };
    let legacy = make(&[]);
    assert!(legacy.status.success());
    let legacy = String::from_utf8(legacy.stdout).unwrap();
    let (facts, floor) = inspect(&legacy).unwrap();
    assert!(floor.is_none());
    assert_eq!(
        legacy,
        lock::create_subject(&facts.coordinate, &facts.report, &[], &[]).unwrap()
    );
    let declared = make(&["--minimum-compiler", "999999.0.0"]);
    assert!(declared.status.success());
    let declared = String::from_utf8(declared.stdout).unwrap();
    let (bound, floor) = inspect(&declared).unwrap();
    assert_eq!(floor.as_deref(), Some("999999.0.0"));
    assert_ne!(facts.subject_digest, bound.subject_digest);
    assert_eq!(facts.report, bound.report);
    assert!(declared.contains(lock::SUBJECT_SCHEMA_V4));
    let altered = declared.replace("999999.0.0", "999998.0.0");
    assert_eq!(inspect(&altered).unwrap_err().code, "SPX-PL603");
    assert!(inspect(&declared.replace(lock::SUBJECT_SCHEMA_V4, lock::SUBJECT_SCHEMA)).is_err());
    let errors = lock::generate(&[declared], &lock::LockOptions::default()).unwrap_err();
    assert_eq!(errors[0].code, "SPX-J147");
    let malformed = make(&["--minimum-compiler", "1.0.0-01"]);
    assert!(!malformed.status.success());
    assert!(malformed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&malformed.stderr).contains("SPX-PL602"));
}
