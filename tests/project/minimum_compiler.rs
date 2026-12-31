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
